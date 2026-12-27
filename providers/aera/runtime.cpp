/* SPDX-License-Identifier: Apache-2.0 */
#include "runtime.hpp"

namespace aera::mobile::peridot {
std::atomic<bool> cancel{false}, exiting{false}, working{false};
std::mutex state_mutex, completion_mutex;
std::condition_variable completion;
Json::Value status(Json::objectValue);
std::string pending_pin,pending_pin_request;
uint64_t pin_request_sequence=0;
void ClearPin(std::string &pin) {
  volatile char *data=pin.data();for(size_t i=0;i<pin.size();++i)data[i]=0;
  pin.clear();
}
std::string SimIdentity(const Bytes &iccid) {
  unsigned char digest[SHA256_DIGEST_LENGTH];
  SHA256(iccid.data(),iccid.size(),digest);
  const char *hex="0123456789abcdef";std::string out;
  for(unsigned char c:digest){out+=hex[c>>4];out+=hex[c&15];}
  return out;
}

std::string Read(const std::string &path,size_t maximum) {
  Fd fd(open(path.c_str(),O_RDONLY|O_CLOEXEC));
  if(fd.get()<0)return {};
  std::string result;char buffer[1024];
  while(result.size()<maximum) {
    ssize_t n=read(fd.get(),buffer,std::min(sizeof(buffer),maximum-result.size()));
    if(n<0&&errno==EINTR)continue;
    if(n<=0)break;
    result.append(buffer,n);
  }
  while(!result.empty()&&(result.back()=='\n'||result.back()=='\r'))result.pop_back();
  return result;
}
bool Write(const std::string &path,const std::string &value,int flags,mode_t mode) {
  Fd fd(open(path.c_str(),flags|O_CLOEXEC|O_NOFOLLOW,mode));
  if(fd.get()<0)return false;
  if((flags&O_CREAT)&&fchmod(fd.get(),mode))return false;
  size_t off=0;
  while(off<value.size()) {
    ssize_t n=write(fd.get(),value.data()+off,value.size()-off);
    if(n<0&&errno==EINTR)continue;
    if(n<=0)return false;
    off+=n;
  }
  return true;
}
bool KnobOn(const char *path) {
  std::string text=Read(path,16);
  const auto space=[](char c){return c==' '||c=='\t'||c=='\r'||c=='\n';};
  while(!text.empty()&&space(text.back()))text.pop_back();
  size_t begin=0;while(begin<text.size()&&space(text[begin]))++begin;
  return text.substr(begin)=="1";
}
void SaveLocked() {
  status["boot_id"]=Read("/proc/sys/kernel/random/boot_id");
  status["pid"]=getpid();status["version"]=1;
  Json::StreamWriterBuilder builder;builder["indentation"]="";
  if(Write(std::string(kStatus)+".new",Json::writeString(builder,status),O_WRONLY|O_CREAT|O_TRUNC))
    rename((std::string(kStatus)+".new").c_str(),kStatus);
}
void Phase(const std::string &state,const std::string &message) {
  std::lock_guard<std::mutex> lock(state_mutex);
  status["state"]=state;status["message"]=message;SaveLocked();
  fprintf(stderr,"mobile: %s: %s\n",state.c_str(),message.c_str());
}
// Logs stay in recovery RAM and never contain SIM identifiers, PINs or IP addresses.
void Log(const std::string &message) {
  const std::string line="aera-cellular: "+message+"\n";
  fputs(line.c_str(),stderr);fflush(stderr);
  (void)Write(std::string(kDirectory)+"/provider.log",line,O_WRONLY|O_CREAT|O_APPEND,0600);
}
void ClearNrLocked() {
  status.removeMember("nr_sample_count");
  for(const char *key:{"nr_system_query_ok","nr_signal_query_ok","nr_lte_service",
      "nr_signal_tlv","nr_active","nr_packet_domain","nr_forbidden","nr_reject"})
    status.removeMember(key);
  for(const char *key:{"nr_service","nr_true_service","nr_nsa_advertised","nr_dcnr_restricted",
      "nr_rsrp_dbm","nr_snr_tenths_db","nr_rsrq_db","nr_summary"})
    status.removeMember(key);
}
void ClearConnectionLocked() {
  ClearNrLocked();
  status["active_subscription"]=0;
  status["connected"]=false;status["registered"]=false;status["signal_valid"]=false;
  status["bars"]=-1;status["signal_dbm"]=0;
  for(const char *key:{"address","gateway","interface","operator","dns1","dns2","effective_apn"})
    status[key]="";
  status.removeMember("mtu");
  // technology and plmn are left as they are: both name the cell the modem is
  // camped on, and turning the data call off does not change the cell. The
  // sample republishes the last reading of each (PersistentServingCell), and a
  // bring-up is what clears them.
}
void CheckCancelled() { if(cancel.load())throw std::runtime_error("Connection cancelled"); }
void Delay(unsigned milliseconds) {
  for(unsigned elapsed=0;elapsed<milliseconds;elapsed+=50) {
    CheckCancelled();std::this_thread::sleep_for(std::chrono::milliseconds(50));
  }
}
std::vector<std::string> Entries(const std::string &directory) {
  std::vector<std::string> out;DIR *dir=opendir(directory.c_str());if(!dir)return out;
  while(auto *entry=readdir(dir))if(entry->d_name[0]!='.')out.emplace_back(entry->d_name);
  closedir(dir);return out;
}
std::string ModemPath() {
  // /sys/class/remoteproc is empty on odin (both recovery and system).
  // The integrated MSS is exposed by the msm_subsys bus instead.
  return kSubsysModemPath;
}
// The odin modem cannot be powered down from userspace (subsys8/state is
// read-only and /dev/subsys_modem answers EINVAL), so after the first connect
// of a boot it stays ONLINE for the rest of that boot. Ownership is therefore
// a fact about the boot, not about a Session object: the worker builds a fresh
// Session for every connect attempt, so it is recorded in a tmpfs file naming
// the boot id that brought the modem up, and every instance reads it here.
bool ModemOwned() {
  const auto owner=Read(kModemOwner);
  const auto boot=Read("/proc/sys/kernel/random/boot_id");
  return !owner.empty()&&!boot.empty()&&owner==boot;
}
void OwnModem() {
  const auto boot=Read("/proc/sys/kernel/random/boot_id");
  if(boot.empty())return;
  if(!Write(kModemOwner,boot+"\n",O_WRONLY|O_CREAT|O_TRUNC,0600))
    Log("Cannot record the modem owner; a later connect may refuse the modem");
}
void DisownModem() { unlink(kModemOwner); }
// The one object that holds the clients this process brought the modem up with,
// for as long as the process lives. Module-level, like the ownership fact above,
// because it is a fact about this process and this boot, not about a connect.
ModemContext &PersistentModem() {
  static ModemContext context;
  return context;
}
void ResetModemContext() {
  ModemContext &context=PersistentModem();
  context.dms.reset();context.nas.reset();context.uim.reset();
  context.wds.reset();context.wda.reset();context.dpm.reset();
  context.subscription=0;context.sim_slot=0;context.sim_id.clear();context.sim_state.clear();
  context.crash_count_at_start.clear();context.open=false;
}
// The PLMN and the RAT the last sample read, held for as long as the process
// lives: a data toggle does not change the cell, but it does make the NAS report
// no serving cell for a while, and Android keeps publishing the last reading
// through that. Module-level, like the context above, so it survives the fresh
// Session a reconnect builds.
ServingCell &PersistentServingCell() {
  static ServingCell cell;
  return cell;
}
void ResetServingCell() {
  ServingCell &cell=PersistentServingCell();
  cell.plmn=0;cell.technology.clear();
}
void CheckModem(const std::string &crash_at_start) {
  const auto modem=ModemPath();
  if(access((modem+"/state").c_str(),F_OK))
    throw std::runtime_error("The modem subsystem disappeared");
  // A subsystem restart puts subsys8/state back to ONLINE on its own, so the
  // state file alone cannot tell a live modem from a firmware crash that took
  // every QRTR endpoint with it. crash_count only grows; an unreadable node is
  // ignored rather than treated as a restart.
  const auto crashes=Read(modem+"/crash_count");
  if(crash_at_start.empty()||crashes.empty()||crashes==crash_at_start)return;
  throw std::runtime_error("The modem subsystem restarted (crash_count "+
      crash_at_start+" -> "+crashes+"); restart the recovery");
}
bool HasRmtfsUio() {
  for(const auto &entry:Entries("/sys/class/uio"))
    if(Read("/sys/class/uio/"+entry+"/name")=="rmtfs")return true;
  return false;
}
std::string Capability() {
  // Odin controls the modem through subsys8; the state file is read-only,
  // so only its presence (not a writable state) is required here. The
  // vendor rmt_storage + tftp_server services are used instead of AERA's
  // bundled helpers, so no helper executable is required.
  if(access((std::string(kSubsysModemPath)+"/state").c_str(),F_OK))
    return "No supported Qualcomm modem control was found";
  Fd transport(socket(42,SOCK_DGRAM|SOCK_CLOEXEC,0));
  if(transport.get()<0)return "The kernel has no QRTR modem transport";
  return {};
}
int Run(const std::vector<std::string> &args) {
  if(args.empty())return -1;
  pid_t pid=fork();if(pid<0)return -1;
  if(pid==0) {
    std::vector<char *> argv;for(const auto &arg:args)argv.push_back(const_cast<char *>(arg.c_str()));
    argv.push_back(nullptr);execv(argv[0],argv.data());_exit(127);
  }
  int result=0;while(waitpid(pid,&result,0)<0)if(errno!=EINTR)return -1;
  return WIFEXITED(result)?WEXITSTATUS(result):-1;
}
// Recovery has no /sbin and no busybox, and toybox ships no ip applet, so
// link/address/route configuration is issued over rtnetlink directly.
void Ip(std::initializer_list<std::string> args,bool required) {
  const std::vector<std::string> a(args);
  try {
    unsigned index=0;Bytes attrs,body;uint16_t type=0,flags=NLM_F_REQUEST|NLM_F_ACK;
    auto Link=[&](const std::string &name) {
      index=if_nametoindex(name.c_str());
      if(!index)throw std::runtime_error("Missing network interface "+name);
    };
    auto Family=[](const std::string &text,in_addr &value) {
      if(inet_pton(AF_INET,text.c_str(),&value)!=1)throw std::runtime_error("Invalid IPv4 address "+text);
      const uint8_t *p=reinterpret_cast<const uint8_t *>(&value.s_addr);return Bytes(p,p+4);
    };
    if(a.size()<3)throw std::runtime_error("Incomplete route control request");
    if(a[0]=="link") {
      Link(a[2]);
      body.assign(sizeof(ifinfomsg),0);
      auto *info=reinterpret_cast<ifinfomsg *>(body.data());
      info->ifi_index=static_cast<int>(index);
      if(a[1]=="del")type=RTM_DELLINK;
      else {
        info->ifi_flags=IFF_UP;info->ifi_change=IFF_UP;
        for(size_t i=3;i<a.size();++i)
          if(a[i]=="mtu"&&i+1<a.size())
            Append(attrs,Attribute(IFLA_MTU,Words({static_cast<uint32_t>(std::stoul(a[++i]))})));
        type=RTM_NEWLINK;
      }
    } else if(a[0]=="addr") {
      const size_t slash=a[2].find('/');
      if(a[1]!="add"||slash==std::string::npos)throw std::runtime_error("Unsupported address request");
      in_addr value{};Bytes raw=Family(a[2].substr(0,slash),value);
      const unsigned prefix=static_cast<unsigned>(std::stoul(a[2].substr(slash+1)));
      if(prefix>32)throw std::runtime_error("Invalid IPv4 prefix "+a[2]);
      std::string device;
      for(size_t i=3;i+1<a.size();++i)if(a[i]=="dev")device=a[i+1];
      Link(device);
      // The kernel needs IFA_LOCAL for the local address; rmnet links are not
      // point-to-point, so IFA_ADDRESS carries the same value as iproute2 does.
      Append(attrs,Attribute(IFA_LOCAL,raw));Append(attrs,Attribute(IFA_ADDRESS,raw));
      body.assign(sizeof(ifaddrmsg),0);
      auto *info=reinterpret_cast<ifaddrmsg *>(body.data());
      info->ifa_family=AF_INET;info->ifa_prefixlen=static_cast<uint8_t>(prefix);
      info->ifa_scope=RT_SCOPE_UNIVERSE;info->ifa_index=index;
      type=RTM_NEWADDR;flags|=NLM_F_CREATE|NLM_F_EXCL;
    } else if(a[0]=="route") {
      in_addr gateway{};std::string device;uint32_t metric=0;bool have_metric=false;
      for(size_t i=2;i<a.size();++i) {
        if(a[i]=="via"&&i+1<a.size())Family(a[++i],gateway);
        else if(a[i]=="dev"&&i+1<a.size())device=a[++i];
        else if(a[i]=="metric"&&i+1<a.size()){metric=static_cast<uint32_t>(std::stoul(a[++i]));have_metric=true;}
      }
      if(!gateway.s_addr||device.empty())throw std::runtime_error("Incomplete default route request");
      Link(device);
      Append(attrs,Attribute(RTA_DST,Bytes(4,0)));
      const uint8_t *g=reinterpret_cast<const uint8_t *>(&gateway.s_addr);
      Append(attrs,Attribute(RTA_GATEWAY,Bytes(g,g+4)));
      Append(attrs,Attribute(RTA_OIF,Words({index})));
      if(have_metric)Append(attrs,Attribute(RTA_PRIORITY,Words({metric})));
      body.assign(sizeof(rtmsg),0);
      auto *info=reinterpret_cast<rtmsg *>(body.data());
      info->rtm_family=AF_INET;info->rtm_table=RT_TABLE_MAIN;info->rtm_protocol=RTPROT_BOOT;
      info->rtm_scope=RT_SCOPE_UNIVERSE;info->rtm_type=RTN_UNICAST;
      if(a[1]=="del")type=RTM_DELROUTE;
      else {type=RTM_NEWROUTE;flags|=NLM_F_CREATE|NLM_F_REPLACE;}
    } else throw std::runtime_error("Unsupported route control request");
    nlmsghdr header{};header.nlmsg_len=sizeof(header)+body.size()+attrs.size();
    header.nlmsg_type=type;header.nlmsg_flags=flags;header.nlmsg_seq=1;
    Bytes packet(header.nlmsg_len);memcpy(packet.data(),&header,sizeof(header));
    memcpy(packet.data()+sizeof(header),body.data(),body.size());
    memcpy(packet.data()+sizeof(header)+body.size(),attrs.data(),attrs.size());
    Fd fd(socket(AF_NETLINK,SOCK_RAW|SOCK_CLOEXEC,NETLINK_ROUTE));
    if(fd.get()<0)throw std::runtime_error("Cannot open route control");
    sockaddr_nl address{};address.nl_family=AF_NETLINK;
    if(bind(fd.get(),reinterpret_cast<sockaddr *>(&address),sizeof(address)))
      throw std::runtime_error("Cannot bind route control");
    if(sendto(fd.get(),packet.data(),packet.size(),0,reinterpret_cast<sockaddr *>(&address),sizeof(address))<0)
      throw std::runtime_error("Cannot send route control request");
    pollfd p{fd.get(),POLLIN,0};uint8_t buffer[4096];
    if(poll(&p,1,3000)<=0)throw std::runtime_error("Route control timed out");
    ssize_t n=recv(fd.get(),buffer,sizeof(buffer),0);
    if(n<static_cast<ssize_t>(NLMSG_LENGTH(sizeof(nlmsgerr))))throw std::runtime_error("Invalid route response");
    auto *reply=reinterpret_cast<nlmsghdr *>(buffer);
    auto *error=reinterpret_cast<nlmsgerr *>(NLMSG_DATA(reply));
    if(reply->nlmsg_type!=NLMSG_ERROR||reply->nlmsg_seq!=1)
      throw std::runtime_error("Invalid route control ACK");
    if(error->error)
      throw std::runtime_error("Kernel rejected "+a[0]+" "+a[1]+" (errno "+
                               std::to_string(-error->error)+")");
  } catch(const std::exception &error) {
    if(!required)return;
    Log("Route control: "+std::string(error.what()));
    throw std::runtime_error("Network interface configuration failed");
  }
}
void Module(const std::string &name) {
  if(access(("/sys/module/"+name).c_str(),F_OK)==0)return;
  for(const auto &root:{"/tmp/vendor_dlkm/lib/modules","/vendor_dlkm/lib/modules",
      "/tmp/vendor/lib/modules","/vendor/lib/modules","/lib/modules",
      "/system/bin"}) {
    Fd fd(open((std::string(root)+"/"+name+".ko").c_str(),O_RDONLY|O_CLOEXEC));
    if(fd.get()<0)continue;
    if(syscall(SYS_finit_module,fd.get(),"",0)==0||errno==EEXIST)return;
  }
  throw std::runtime_error("Missing or incompatible kernel module: "+name);
}
IpaData Ipa(IpaData data) {
  // The three per-call ioctls share one throw message, so which of them the
  // kernel refused is invisible afterwards: every request states its op and all
  // six words before it is sent, and again with the errno if it fails.
  std::string words;
  for(uint32_t word:data)words+=" "+std::to_string(word);
  Log("IPA request op "+std::to_string(data[0])+" words"+words);
  Fd fd(socket(AF_INET,SOCK_DGRAM|SOCK_CLOEXEC,0));
  ifreq request{};strcpy(request.ifr_name,"rmnet_ipa0");
  request.ifr_data=reinterpret_cast<char *>(data.data());
  if(fd.get()<0||ioctl(fd.get(),0x89fd,&request)) {
    const int error=errno;
    Log("IPA request op "+std::to_string(data[0])+" words"+words+
        " failed with errno "+std::to_string(error));
    // EINVAL is what the kernel answers for aggregation (6) and formats (7) when
    // it already holds that programming, which is the state a reconnect on the
    // persistent context starts from: the requests are already in effect, so
    // carrying on is correct. Op 5 (mux/netdev registration) and every other
    // errno stay fatal.
    if(error==EINVAL&&(data[0]==6||data[0]==7)) {
      Log("IPA op "+std::to_string(data[0])+" returned EINVAL; treating as already programmed");
      return data;
    }
    throw std::runtime_error("The kernel IPA data ioctl failed (errno "+
                             std::to_string(error)+")");
  }
  return data;
}
Bytes Attribute(uint16_t type,const Bytes &value) {
  Bytes b;Put16(b,value.size()+4);Put16(b,type);b.insert(b.end(),value.begin(),value.end());
  b.resize((b.size()+3)&~size_t(3));return b;
}
void Append(Bytes &a,const Bytes &b){a.insert(a.end(),b.begin(),b.end());}
Bytes StringBytes(const std::string &s){Bytes b(s.begin(),s.end());b.push_back(0);return b;}
static std::string Hex32(uint32_t value) {
  static const char digits[]="0123456789abcdef";std::string out(8,'0');
  for(int i=7;i>=0;--i){out[static_cast<size_t>(i)]=digits[value&15];value>>=4;}
  return out;
}
static bool HexWord(const std::string &text,uint32_t &out) {
  size_t i=text.size()>2&&text[0]=='0'&&(text[1]=='x'||text[1]=='X')?2:0;
  if(i>=text.size()||text.size()-i>8)return false;
  uint32_t value=0;
  for(;i<text.size();++i) {
    const char c=text[i];unsigned digit;
    if(c>='0'&&c<='9')digit=static_cast<unsigned>(c-'0');
    else if(c>='a'&&c<='f')digit=static_cast<unsigned>(c-'a'+10);
    else if(c>='A'&&c<='F')digit=static_cast<unsigned>(c-'A'+10);
    else return false;
    value=(value<<4)|digit;
  }
  out=value;return true;
}
// A/B knob (see kRmnetFlags): "flags mask" as two hexadecimal 32-bit values.
// The default is the pair the .fixed build carried, which did pass downlink
// traffic on odin; the INGRESS_DEAGGREGATION|INGRESS_MAP_COMMANDS value it was
// replaced with was never verified on hardware.
RmnetFlags ReadRmnetFlags() {
  RmnetFlags result;
  const auto text=Read(kRmnetFlags,256);
  if(text.empty())return result;
  std::istringstream line(text);std::string flags_text,mask_text,extra;
  uint32_t flags=0,mask=0;
  if(!(line>>flags_text>>mask_text)||(line>>extra)||
     !HexWord(flags_text,flags)||!HexWord(mask_text,mask)) {
    result.source="default, rmnet-flags unparsable";
    return result;
  }
  result.flags=flags;result.mask=mask;result.source="from rmnet-flags";
  return result;
}
void CreateLink() {
  unsigned parent=if_nametoindex("rmnet_ipa0");
  if(!parent||if_nametoindex(kInterface))throw std::runtime_error("Mobile network interface is already in use");
  Fd fd(socket(AF_NETLINK,SOCK_RAW|SOCK_CLOEXEC,NETLINK_ROUTE));
  if(fd.get()<0)throw std::runtime_error("Cannot open route control");
  sockaddr_nl addr{};addr.nl_family=AF_NETLINK;
  if(bind(fd.get(),reinterpret_cast<sockaddr *>(&addr),sizeof(addr)))throw std::runtime_error("Cannot bind route control");
  // IFLA_RMNET_FLAGS is {u32 flags,u32 mask}: mask selects the bits applied to
  // the port. The pair is a connect-time A/B knob (kRmnetFlags) rather than a
  // constant: ingress deaggregation is the downlink path, and the hardcoded
  // INGRESS_DEAGGREGATION|INGRESS_MAP_COMMANDS value it replaced was never
  // verified on hardware. Mux id stays 1, matching the WDS 0x00a2 bind and the
  // IPA mux.
  const auto flags=ReadRmnetFlags();
  Log("rmnet flags 0x"+Hex32(flags.flags)+"/0x"+Hex32(flags.mask)+" ("+flags.source+")");
  Bytes data=Attribute(1,Bytes{1,0});
  Append(data,Attribute(2,Words({flags.flags,flags.mask})));
  Bytes info=Attribute(1,StringBytes("rmnet"));Append(info,Attribute(2|NLA_F_NESTED,data));
  Bytes attrs=Attribute(IFLA_LINK,Words({parent}));Append(attrs,Attribute(IFLA_IFNAME,StringBytes(kInterface)));
  Append(attrs,Attribute(IFLA_LINKINFO|NLA_F_NESTED,info));
  nlmsghdr header{};header.nlmsg_len=sizeof(header)+sizeof(ifinfomsg)+attrs.size();
  header.nlmsg_type=RTM_NEWLINK;header.nlmsg_flags=NLM_F_REQUEST|NLM_F_ACK|NLM_F_CREATE|NLM_F_EXCL;header.nlmsg_seq=1;
  Bytes packet(header.nlmsg_len);memcpy(packet.data(),&header,sizeof(header));
  memcpy(packet.data()+sizeof(header)+sizeof(ifinfomsg),attrs.data(),attrs.size());
  if(sendto(fd.get(),packet.data(),packet.size(),0,reinterpret_cast<sockaddr *>(&addr),sizeof(addr))<0)
    throw std::runtime_error("Cannot create mobile network interface");
  pollfd p{fd.get(),POLLIN,0};uint8_t buffer[4096];
  if(poll(&p,1,3000)<=0)throw std::runtime_error("Route control timed out");
  ssize_t n=recv(fd.get(),buffer,sizeof(buffer),0);
  if(n<static_cast<ssize_t>(NLMSG_LENGTH(sizeof(nlmsgerr))))throw std::runtime_error("Invalid route response");
  auto *reply=reinterpret_cast<nlmsghdr *>(buffer);
  auto *error=reinterpret_cast<nlmsgerr *>(NLMSG_DATA(reply));
  if(reply->nlmsg_type!=NLMSG_ERROR||reply->nlmsg_seq!=1)
    throw std::runtime_error("Invalid rmnet rtnetlink ACK");
  if(error->error)
    throw std::runtime_error("Kernel rejected rmnet link (errno "+
                             std::to_string(-error->error)+")");
}
std::string Address(const Values &v,uint8_t tag) {
  const auto &b=Field(v,tag);if(b.size()!=4)return {};
  in_addr address{htonl(U32(b.data()))};char text[INET_ADDRSTRLEN];
  return inet_ntop(AF_INET,&address,text,sizeof(text))?text:"";
}
int Prefix(const std::string &netmask) {
  in_addr a{};if(inet_pton(AF_INET,netmask.c_str(),&a)!=1)throw std::runtime_error("Missing IPv4 netmask");
  uint32_t mask=ntohl(a.s_addr);int prefix=0;
  while(mask&0x80000000){++prefix;mask<<=1;}
  if(mask)throw std::runtime_error("Invalid IPv4 netmask");
  return prefix;
}
bool WifiConnected() {
  if(Read("/sys/class/net/wlan0/carrier")!="1")return false;
  Fd fd(socket(AF_INET,SOCK_DGRAM|SOCK_CLOEXEC,0));
  ifreq request{};strcpy(request.ifr_name,"wlan0");
  if(fd.get()<0||ioctl(fd.get(),SIOCGIFADDR,&request)||
      !reinterpret_cast<sockaddr_in *>(&request.ifr_addr)->sin_addr.s_addr)return false;
  std::istringstream routes(Read("/proc/net/route"));std::string line;
  while(std::getline(routes,line)) {
    std::istringstream fields(line);std::string iface,destination,gateway;unsigned flags=0;
    if(fields>>iface>>destination>>gateway>>std::hex>>flags)
      if(iface=="wlan0"&&destination=="00000000"&&(flags&1))return true;
  }
  return false;
}
// The carrier line on its own. WifiConnected() also needs the address and the
// default route, and both arrive only when DHCP completes, so it stays false for
// the whole interval in which an association is already under way.
bool WifiCarrierUp() { return Read("/sys/class/net/wlan0/carrier")=="1"; }

}
