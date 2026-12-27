/* SPDX-License-Identifier: Apache-2.0 */
#include "session.hpp"

namespace aera::mobile::peridot {
std::map<unsigned,std::string> Session::SimIdentities(QmiClient &uim) {
  std::map<unsigned,std::string> out;
  for(const auto &entry:ParseSimIdentifiers(Field(uim.Call(0x47,{},5,&cancel),0x10)))
    out[entry.first]=SimIdentity(entry.second);
  return out;
}
int Session::WaitForSim(QmiClient &uim,int subscription) {
  std::map<unsigned,std::string> identities;
  try {
    identities=SimIdentities(uim);
  }catch(const std::exception &){CheckCancelled();}
  unsigned initializing=0,polls=0;
  bool activation_attempted=false;
  const std::string request=std::to_string(getpid())+"-"+std::to_string(++pin_request_sequence);
  while(true) {
    CheckCancelled();CheckHelpers();
    if(++polls%10==0) {
      try{identities=SimIdentities(uim);}catch(const std::exception &){CheckCancelled();}
    }
    const auto cards=ParseSimCards(Field(uim.Call(0x2f,{},5,&cancel),0x10));
    const int resolved=ResolveSimSubscription(cards,subscription);
    const uint16_t index=resolved==2?cards.secondary:cards.primary;
    const SimCard *selected=nullptr;
    Json::Value sims(Json::arrayValue);
    for(const auto &card:cards.cards) {
      Json::Value sim;sim["slot"]=card.slot;sim["id"]=identities[card.slot];
      sim["state"]=SimState(card);sim["retries"]=card.retries;sims.append(sim);
      if(card.slot==unsigned((index>>8)+1)&&card.application==unsigned(index&255))selected=&card;
    }
    if(!selected) {
      // UIM may advertise both indexes as 0xffff for several seconds after
      // MSS starts, before the modem assigns the existing SIM application.
      // Give it a chance to settle instead of issuing a premature change.
      if(!activation_attempted&&polls>=12) {
        const auto *candidate=ProvisioningCandidate(cards,resolved);
        if(candidate) {
          // One request only, even if its response times out. Query the
          // modem afterwards; never repeatedly activate or submit a PIN
          activation_attempted=true;
          Phase("initializing","Activating SIM application");
          try { uim.Call(0x38,ProvisioningRequest(*candidate,resolved),10,&cancel); }
          catch(const QmiError &) { throw; }
          catch(const std::exception &) { CheckCancelled(); }
          Delay(500);continue;
        }
      }
      {
        std::lock_guard<std::mutex> lock(state_mutex);status["sims"]=sims;
        status["sim_state"]="initializing";status["state"]="initializing";
        status["message"]="Preparing SIM";SaveLocked();
      }
      if(++initializing>120)throw std::runtime_error("The selected data SIM has no provisioning application");
      Delay(500);continue;
    }
    if(selected->slot>2)throw std::runtime_error("Unsupported SIM slot");
    const auto state=SimState(*selected);
    const std::string identity=identities[selected->slot];
    {
      std::lock_guard<std::mutex> lock(state_mutex);
      status["sims"]=sims;status["sim_slot"]=selected->slot;status["sim_id"]=identity;
      status["pin_retries"]=selected->retries;status["pin_request"]=request;
      status["sim_state"]=state;
      if(state!="ready") {
        status["state"]=pending_pin.empty()?state:"verifying_pin";status["message"]=state=="pin_required"?"SIM PIN required":
          state=="puk_required"?"SIM requires PUK. Unlock it in Android":
          state=="blocked"?"SIM is blocked":state=="absent"?"Selected SIM is not present":"Preparing SIM";
      }
      SaveLocked();
    }
    if(state=="ready")return resolved;
    if(state=="absent")throw std::runtime_error("Selected SIM is not present");
    if(state=="initializing"&&++initializing>120)throw std::runtime_error("SIM initialization timed out");
    std::string pin;
    {
      std::lock_guard<std::mutex> lock(state_mutex);
      if(pending_pin_request==request)pin.swap(pending_pin);
      pending_pin_request.clear();
    }
    if(!pin.empty()) {
      if(state!="pin_required") {ClearPin(pin);continue;}
      Bytes payload,info{static_cast<uint8_t>(selected->universal?3:1),static_cast<uint8_t>(pin.size())};
      info.insert(info.end(),pin.begin(),pin.end());ClearPin(pin);
      Tlv(payload,1,{static_cast<uint8_t>(selected->slot==1?6:7),0});Tlv(payload,2,info);
      std::fill(info.begin(),info.end(),0);
      Phase("verifying_pin","Verifying SIM PIN");
      std::string outcome="success";
      try {
        if(!identity.empty()&&SimIdentities(uim)[selected->slot]!=identity)
          throw std::runtime_error("SIM changed before PIN verification");
        uim.Call(0x26,payload,10,&cancel);
      }
      catch(const QmiError &){outcome="failed";}
      catch(const std::exception &){outcome="unknown";}
      std::fill(payload.begin(),payload.end(),0);
      {
        std::lock_guard<std::mutex> lock(state_mutex);
        status["pin_result"]["request"]=request;status["pin_result"]["id"]=identity;
        status["pin_result"]["outcome"]=outcome;SaveLocked();
      }
      // Even on a transport timeout, only query status; never resend a PIN
      CheckCancelled();
    }
    Delay(500);
  }
}
Session::~Session(){try{Stop();}catch(const std::exception &e){fprintf(stderr,"mobile cleanup: %s\n",e.what());}}
pid_t Session::Spawn(const std::string &name,const std::vector<std::string> &arguments) {
  pid_t pid=fork();if(pid<0)throw std::runtime_error("Cannot start modem helper");
  if(pid==0) {
    setsid();
    int log=open((std::string(kDirectory)+"/"+name+".log").c_str(),O_WRONLY|O_CREAT|O_APPEND|O_CLOEXEC,0600);
    int input=open("/dev/null",O_RDONLY);
    if(log<0||input<0)_exit(126);
    dup2(log,STDOUT_FILENO);dup2(log,STDERR_FILENO);dup2(input,STDIN_FILENO);
    setenv("AERA_CELLULAR_FIRMWARE",firmware.c_str(),1);
    std::string executable=std::string(kHelperDirectory)+"/"+name;
    std::vector<char *> argv{const_cast<char *>(executable.c_str())};
    for(const auto &arg:arguments)argv.push_back(const_cast<char *>(arg.c_str()));
    argv.push_back(nullptr);execv(executable.c_str(),argv.data());_exit(127);
  }
  return pid;
}
bool Session::Alive(pid_t pid) {
  int result=0;return pid>0&&waitpid(pid,&result,WNOHANG)==0;
}
void Session::CheckHelpers() {
  // Odin serves modem RAM storage with the vendor rmt_storage (QRTR 14) and
  // tftp_server (QRTR 4096) daemons, which AERA does not supervise; only the
  // modem subsystem node itself is observed here, and the restart check lives
  // with the persistent context whose clients it answers for.
  CheckModem(PersistentModem().crash_count_at_start);
}
// A QMI client that names a firmware restart where its requests fail: the
// transport that times out cannot see crash_count, so the check above is asked
// on the failure path, before the timeout reaches the caller and is reported as
// a slow network. A request that is answered asks nothing. The hook names the
// persistent context, never a Session, because these clients outlive every one.
QmiClient Session::Client(const Endpoint &endpoint) {
  return QmiClient(endpoint,[]{CheckModem(PersistentModem().crash_count_at_start);});
}
void Session::PrepareFirmware() {
  // Odin mounts the modem firmware under /vendor/firmware_mnt/image before
  // recovery gets here (modem.mdt + modem.b00..b28 already present), so no
  // modemfirmware partition mount is needed here.
  firmware=kFirmwarePath;
  if(access((firmware+"/modem.mdt").c_str(),R_OK))
    throw std::runtime_error("Odin modem firmware lacks image/modem.mdt");
  // Only after the firmware directory is validated, temporarily select its
  // firmware directory. Restore the original global lookup on cleanup.
  old_firmware_path=Read(kFirmwarePathKnob);
  if(!Write(kFirmwarePathKnob,firmware))
    throw std::runtime_error("Cannot configure the modem firmware lookup path");
  firmware_path_changed=true;
  Log(std::string("Firmware lookup path ")+kFirmwarePathKnob+" set to "+firmware+
              " (was "+(old_firmware_path.empty()?"empty":old_firmware_path)+
              "); the loader does not search /etc/firmware until it is restored");
}
// Released as soon as the modem has loaded its own firmware, not at Stop(): while
// the knob is overridden the loader does not search /etc/firmware, where the WLAN
// firmware lives, so a Wi-Fi first brought up during a data call would miss it.
void Session::RestoreFirmwarePath() {
  if(!firmware_path_changed)return;
  // Never clobber a path a third party wrote during the window.
  if(Read(kFirmwarePathKnob)!=firmware) {
    Log(std::string("Firmware lookup path ")+kFirmwarePathKnob+
                " was changed during the modem start; leaving it as it is");
  } else if(!Write(kFirmwarePathKnob,old_firmware_path.empty()?"\n":old_firmware_path)) {
    throw std::runtime_error("Cannot restore the global firmware lookup path");
  } else {
    Log(std::string("Firmware lookup path ")+kFirmwarePathKnob+" restored to "+
                (old_firmware_path.empty()?"empty":old_firmware_path)+
                "; /etc/firmware is searched again");
  }
  firmware_path_changed=false;
}
Endpoint Session::Find(const std::vector<Endpoint> &endpoints,uint32_t service,uint32_t node) {
  for(const auto &e:endpoints)if(e.service==service&&(e.instance>>8)==0&&(node==UINT32_MAX||e.node==node))return e;
  throw std::runtime_error("Required modem service "+std::to_string(service)+" is unavailable");
}
// What a resolver file holds, as the log may state it: Log() never carries an IP
// address, so the shape and the size are what diagnose a file that is rewritten
// on every Wi-Fi association.
static std::string ResolverShape(const std::string &text) {
  if(text.empty())return "empty";
  size_t lines=0;for(char c:text)if(c=='\n')++lines;
  return std::to_string(lines+1)+" line(s), "+std::to_string(text.size())+" bytes";
}
void Session::Dns() {
  // A Wi-Fi carrier that is up owns the resolver for the whole association, not
  // only from the moment DHCP has landed: the carrier comes up first and the
  // address and default route follow, so WifiConnected() is false throughout that
  // interval and the resolver was rewritten and restored on every association.
  // Trade-off: a carrier that comes up and never gets an address leaves the
  // cellular DNS uninstalled as well. That is accepted, because writing and
  // rewriting the resolver on every association is worse.
  if(WifiCarrierUp()) { RestoreDns();return; }
  // AERA's Wi-Fi-off path can retain a default route. Delete only routes
  // belonging to a WLAN whose carrier is down, never another active link.
  std::istringstream routes(Read("/proc/net/route"));std::string line;
  while(std::getline(routes,line)) {
    std::istringstream fields(line);std::string iface,destination,gateway;
    fields>>iface>>destination>>gateway;
    if(iface=="wlan0"&&destination=="00000000"&&Read("/sys/class/net/wlan0/carrier")!="1") {
      uint32_t raw=0;std::istringstream(gateway)>>std::hex>>raw;
      in_addr a{raw};char text[INET_ADDRSTRLEN];
      if(inet_ntop(AF_INET,&a,text,sizeof(text)))Ip({"route","del","default","via",text,"dev",iface},false);
    }
  }
  if(dns_owned)return;
  struct stat resolver{};
  const int existing=lstat("/etc/resolv.conf",&resolver);
  if((existing&&errno!=ENOENT)||(!existing&&!S_ISREG(resolver.st_mode)))
    throw std::runtime_error("Unsupported recovery resolver file");
  old_resolv_exists=existing==0;
  struct statfs fs{};
  // Only change resolver files in recovery RAM.
  if(statfs(old_resolv_exists?"/etc/resolv.conf":"/etc",&fs)||
      (static_cast<unsigned long>(fs.f_type)!=0x01021994UL&&static_cast<unsigned long>(fs.f_type)!=0x858458f6UL))
    throw std::runtime_error("Resolver configuration is not in volatile recovery memory");
  old_resolv=Read("/etc/resolv.conf");
  own_resolv="nameserver "+dns1+"\nnameserver "+dns2;
  char value[PROPERTY_VALUE_MAX];
  property_get("net.dns1",value,"");old_dns[0]=value;
  property_get("net.dns2",value,"");old_dns[1]=value;
  if(!Write("/etc/resolv.conf",own_resolv+"\n",O_WRONLY|O_CREAT|O_TRUNC,0644))
    throw std::runtime_error("Cannot configure mobile DNS");
  property_set("net.dns1",dns1.c_str());property_set("net.dns2",dns2.c_str());dns_owned=true;
  Log("Resolver /etc/resolv.conf taken over for cellular data: wrote "+
              ResolverShape(own_resolv)+"; the file "+
              (old_resolv_exists?"existed before ("+ResolverShape(old_resolv)+")":
                                 std::string("did not exist before")));
}
void Session::RestoreDns() {
  if(!dns_owned)return;
  if(Read("/etc/resolv.conf")==own_resolv) {
    if(old_resolv_exists)Write("/etc/resolv.conf",old_resolv+"\n",O_WRONLY|O_TRUNC);
    // Keep the inode stable for read-only resolver mounts in plugin jails.
    else Write("/etc/resolv.conf","",O_WRONLY|O_TRUNC);
    Log("Resolver /etc/resolv.conf restored: wrote "+
                (old_resolv_exists?ResolverShape(old_resolv):std::string("empty"))+
                "; the file "+(old_resolv_exists?
                    std::string("existed before the cellular value was installed"):
                    std::string("did not exist before and is kept in place, empty")));
  } else {
    Log("Resolver /etc/resolv.conf left as it is: it no longer holds the cellular value ("+
                ResolverShape(Read("/etc/resolv.conf"))+"); the file "+
                (old_resolv_exists?"existed before":
                                   std::string("did not exist before")));
  }
  char value[PROPERTY_VALUE_MAX];
  property_get("net.dns1",value,"");if(value==dns1)property_set("net.dns1",old_dns[0].c_str());
  property_get("net.dns2",value,"");if(value==dns2)property_set("net.dns2",old_dns[1].c_str());
  dns_owned=false;
}
void Session::WatchNetwork() {
  // Route/DNS handover must not wait for NAS/WDS requests to finish
  network_worker=std::thread([this] {
    try {
      while(!network_stop.load()&&!cancel.load()) {
        Dns();
        for(int i=0;i<5&&!network_stop.load()&&!cancel.load();++i)
          std::this_thread::sleep_for(std::chrono::milliseconds(50));
      }
    }catch(const std::exception &error) {
      std::lock_guard<std::mutex> lock(network_mutex);network_error=error.what();
    }
  });
}
void Session::SignalSample(const std::atomic<bool> *stop) {
  bool registered=false;std::string rat;int dbm=0;
  Values serving, nr_system_info, nr_signal_info;
  bool nr_system_ok=false,nr_signal_ok=false;
  try { serving=nas->Call(0x24,{},3,stop); }
  catch(const QmiError &error) {
    if(error.code!=74)throw;
    if(stop)CheckCancelled();
  }
  const auto &system=Field(serving,1);
  if(system.size()>=5&&system[4]<=system.size()-5)registered=system[0]==1&&system[2]==1;
  // Get System Info is read-only. NR service advertised/available is NOT
  // proof that a 5G secondary cell is carrying a data connection.
  try {nr_system_info=nas->Call(0x4d,{},3,stop);nr_system_ok=true;}
  catch(const std::exception &){if(stop)CheckCancelled();}
  try {nr_signal_info=nas->Call(0x4f,{},3,stop);nr_signal_ok=true;}
  catch(const std::exception &){if(stop)CheckCancelled();}
  if(!registered&&handle&&wds) {
    // Legacy NAS may report detached even while LTE data is connected.
    if(!nr_system_ok) {
      try {nr_system_info=nas->Call(0x4d,{},3,stop);nr_system_ok=true;}
      catch(const std::exception &){if(stop)CheckCancelled();}
    }
    const auto &lte=Field(nr_system_info,0x14);
    if(lte.size()>=2&&lte[0]==2&&lte[1]==2)registered=true;
  }
  const auto nr=ObserveNr(nr_system_ok?&nr_system_info:nullptr,
                          nr_signal_ok?&nr_signal_info:nullptr);
  // Signal Info carries one TLV per RAT and the modem fills whichever ones it
  // measured, so each is read on its own length and range. Gating the read on
  // the serving system's RAT list made every branch unreachable once a
  // re-registration emptied that list: the sample then reported no signal at
  // all while the modem was registered. A value outside -160..-20 dBm is not a
  // measurement, so a RAT whose TLV is absent or holds a sentinel falls through
  // to the next one: an active NR measurement first, then the LTE anchor, then
  // 3G, then 2G. The RAT that produced the level also names the technology.
  const auto &lte_signal=Field(nr_signal_info,0x14);
  const auto &wcdma_signal=Field(nr_signal_info,0x13);
  const auto &gsm_signal=Field(nr_signal_info,0x12);
  const auto measured=[](int value) {return value>=-160&&value<=-20;};
  if(nr.nr_signal_active) {dbm=nr.rsrp_dbm;rat="5G";}
  else if(lte_signal.size()>=4&&measured(static_cast<int16_t>(U16(lte_signal.data()+2)))) {
    dbm=static_cast<int16_t>(U16(lte_signal.data()+2));rat="4G";
  } else if(!wcdma_signal.empty()&&measured(static_cast<int8_t>(wcdma_signal[0]))) {
    dbm=static_cast<int8_t>(wcdma_signal[0]);rat="3G";
  } else if(!gsm_signal.empty()&&measured(static_cast<int8_t>(gsm_signal[0]))) {
    dbm=static_cast<int8_t>(gsm_signal[0]);rat="2G";
  }
  // Registration is published on its own and is not a precondition for a
  // readable level: the modem can measure a cell it is not attached to.
  const bool valid=dbm>=-160&&dbm<=-20;
  int bars=-1;
  if(valid) {
    const bool rsrp=rat=="4G"||rat=="5G";
    bars=rsrp?(dbm>=-95?4:dbm>=-105?3:dbm>=-115?2:dbm>=-125?1:0):
               (dbm>=-75?4:dbm>=-85?3:dbm>=-95?2:dbm>=-105?1:0);
  }
  const std::string nr_summary=nr.Summary();
  bool changed=false;
  {
    std::lock_guard<std::mutex> lock(state_mutex);
    changed=status.get("nr_summary","").asString()!=nr_summary;
    status["nr_sample_count"]=status.get("nr_sample_count",0).asUInt()+1;
    status["nr_summary"]=nr_summary;
    status["nr_system_query_ok"]=nr.system_query_ok;
    status["nr_signal_query_ok"]=nr.signal_query_ok;
    status["nr_lte_service"]=nr.lte_service;
    status["nr_service"]=nr.nr_service;status["nr_true_service"]=nr.nr_true_service;
    status["nr_nsa_advertised"]=nr.eutra_nr;
    status["nr_dcnr_restricted"]=nr.dcnr_restricted;
    status["nr_signal_tlv"]=nr.nr_signal_tlv;status["nr_active"]=nr.nr_signal_active;
    status["nr_packet_domain"]=nr.nr_packet_domain;
    status["nr_forbidden"]=nr.nr_forbidden;status["nr_reject"]=nr.nr_reject;
    if(nr.nr_signal_active)status["nr_rsrp_dbm"]=nr.rsrp_dbm;
    else status.removeMember("nr_rsrp_dbm");
    if(nr.snr_valid)status["nr_snr_tenths_db"]=nr.snr_tenths;
    else status.removeMember("nr_snr_tenths_db");
    if(nr.rsrq_valid)status["nr_rsrq_db"]=nr.rsrq_db;
    else status.removeMember("nr_rsrq_db");
    status["registered"]=registered;
    status["signal_valid"]=valid;status["signal_dbm"]=valid?dbm:0;status["bars"]=bars;
    const auto &operator_info=Field(serving,0x12);
    if(operator_info.size()>=5&&operator_info[4]<=operator_info.size()-5)
      status["operator"]=std::string(operator_info.begin()+5,operator_info.begin()+5+operator_info[4]);
    // TLV 0x12 is the IDL's Current PLMN: {MCC guint16, MNC guint16, description},
    // the two codes as numbers in little-endian order and then the network's own
    // name as a string, which is the text the `operator` field above is taken
    // from. MCC 460 with MNC 11 is published as 46011 and with MNC 111 as 460111,
    // the five or six digits the recovery UI names a carrier by. The PLMN names an
    // operator, not a person, so it may appear here; it is still never logged,
    // and no TAC, cell id or subscriber identity is added.
    int plmn=0;
    if(operator_info.size()>=4) {
      const int mcc=U16(operator_info.data()),mnc=U16(operator_info.data()+2);
      // A mobile country code is three digits and a network code one to three:
      // anything else is not a PLMN, so nothing is published then.
      if(mcc>=200&&mcc<=999&&mnc>0&&mnc<=999)plmn=mnc<100?mcc*100+mnc:mcc*1000+mnc;
    }
    // The PLMN and the RAT name the cell the modem is camped on, so they are kept
    // as the last reading and published again by a sample that reports none: after
    // a data toggle the NAS answers "detached, no serving cell" for a while while
    // the cell is unchanged, and a reconnect must not make either disappear. The
    // level, the bars and signal_valid above stay fresh-only: they are
    // measurements, and a stale measurement is not one.
    ServingCell &cell=PersistentServingCell();
    if(plmn)cell.plmn=plmn;
    if(!rat.empty())cell.technology=rat;
    if(cell.plmn)status["plmn"]=cell.plmn;
    status["technology"]=cell.technology;
    SaveLocked();
  }
  if(changed)Log("NR status: "+nr_summary);
}
// No data call exists here, so there is no data handle and no WDS client: the
// connected-only branches of SignalSample() stay out of it and the sample is
// registration and the radio measurement alone. A failed sample throws before
// anything is written, so the caller keeps the last good value.
void Session::SampleIdleSignal() {
  Adopt();
  SignalSample(nullptr);
}
// Never log raw modem identity or cell information.
bool Session::LteServiceAvailable() {
  const auto info=nas->Call(0x4d,{},5,&cancel);
  const auto &lte=Field(info,0x14);
  const auto &v2=Field(info,0x19);
  // If the LTE v2 TLV is present, require its complete non-identifying
  // fixed header before checking domain, forbidden and rejection flags.
  if(!v2.empty()&&v2.size()<19)
    throw std::runtime_error("Truncated LTE system information");
  const bool service=lte.size()>=2&&lte[0]==2&&lte[1]==2;
  bool domain_ok=true,capability_ok=true,forbidden=false,rejected=false;
  if(v2.size()>=2&&v2[0])domain_ok=v2[1]==2||v2[1]==3;
  if(v2.size()>=4&&v2[2])capability_ok=v2[3]==2||v2[3]==3;
  if(v2.size()>=8&&v2[6])forbidden=v2[7]!=0;
  // Do not log PLMN, TAC, cell IDs or raw NAS fields.
  if(v2.size()>=19&&v2[16])rejected=true;
  Log("LTE service check: available="+std::to_string(service)+
              " v2="+(v2.empty()?std::string("absent"):std::string("present"))+
              " packet-domain="+std::to_string(domain_ok)+
              " packet-capability="+std::to_string(capability_ok)+
              " forbidden="+std::to_string(forbidden)+
              " rejection-indicator="+std::to_string(rejected));
  bool emergency_only=false;
  try {
    const auto preference=nas->Call(0x34,{},5,&cancel);
    const auto &emergency=Field(preference,0x10);
    emergency_only=emergency.size()==1&&emergency[0]!=0;
    Log(std::string("Network preference: emergency-only=")+
                (emergency.empty()?"unknown":emergency_only?"yes":"no")+
                "");
  }catch(const std::exception &) {
    CheckCancelled();
    Log("Network selection preference unavailable");
  }
  return service&&domain_ok&&capability_ok&&!forbidden&&!rejected&&!emergency_only;
}
void Session::BindSubscription(int subscription) {
  BindDataSubscription(subscription);
  Bytes nas_binding;Tlv(nas_binding,1,{static_cast<uint8_t>(subscription-1)});
  nas->Call(0x45,nas_binding,6,&cancel);
}
// The WDS half of the bind, which a data call re-issues on every connect. The
// NAS half above is bring-up only: Android does not send it again after a data
// toggle because its NAS client, and the binding it carries, were never released.
void Session::BindDataSubscription(int subscription) {
  if(subscription!=1&&subscription!=2)throw std::runtime_error("Invalid data subscription");
  Bytes binding;Tlv(binding,1,Words({static_cast<uint32_t>(subscription)}));
  wds->Call(0xaf,binding,6,&cancel);
  const auto bound=wds->Call(0xb0,{},6,&cancel);
  const auto &selected=Field(bound,0x10);
  if(selected.size()!=4||U32(selected.data())!=static_cast<uint32_t>(subscription))
    throw std::runtime_error("The modem did not select the requested data SIM");
}
bool Session::SetRestartLevel(const std::string &node) {
  if(access(node.c_str(),F_OK))return false;
  const auto before=Read(node);
  // Kernels disagree on the token for RESET_SUBSYS_COUPLED: string nodes take
  // "related", others take the numeric enum. Confirm by reading back so the
  // log states what the node actually holds instead of what we hoped.
  for(const auto *token:{"related","RELATED","1"}) {
    if(!Write(node,token))continue;
    const auto after=Read(node);
    const bool coupled=after=="related"||after=="RELATED"||after=="1";
    // Accept a read-back that reports a coupled level; an unchanged or
    // unreported value means the node did not take the token.
    if(!coupled&&!after.empty()&&after==before)continue;
    Log(node+" = "+(after.empty()?std::string("accepted (level not reported)"):after)+
                " (was "+(before.empty()?"unreadable":before)+")");
    return true;
  }
  return false;
}
void Session::LimitRestartLevel() {
  // aera4 ended in ro.boot.bootreason=kernel_panic,modem: the odin modem
  // subsystem defaults to restart_level=system, so any modem fault escalates
  // into a whole-device reset and takes recovery plus adb with it. RELATED
  // downgrades that to a subsystem restart. Best effort only: a missing or
  // read-only node must never break the dial-up path.
  std::vector<std::string> nodes{modem+"/restart_level"};
  // subsys0 carries the IPA firmware (ipa_fws); the historical recipe writes
  // its restart level alongside the modem one.
  const auto parent=modem.substr(0,modem.find_last_of('/'));
  if(!parent.empty())nodes.push_back(parent+"/subsys0/restart_level");
  for(const auto &node:nodes)
    if(!SetRestartLevel(node))
      Log(node+" is absent or not writable; a modem fault may still reset the device");
}
void Session::AcquireLease() {
  Log("Acquiring AERA storage-operation lease");
  lease.reset(open(kLease,O_RDWR|O_CREAT|O_CLOEXEC|O_NOFOLLOW,0600));
  if(lease.get()<0||flock(lease.get(),LOCK_SH|LOCK_NB))throw std::runtime_error("Finish the current storage operation first");
}
void Session::StartModem() {
  AcquireLease();
  const auto reason=Capability();if(!reason.empty())throw std::runtime_error(reason);
  modem=ModemPath();
  // Only ONLINE means a modem started outside AERA mobile data. An unstarted
  // PIL subsystem on odin reports OFFLINING rather than OFFLINE, so both
  // values are a modem this session may still take over. The modem cannot be
  // powered down from userspace, so it stays ONLINE for the rest of the boot
  // once anything brought it up; a modem this daemon started is therefore
  // accepted on every later connect, and only a modem owned by another boot
  // (or by nothing recorded at all) is refused.
  if(Read(modem+"/state")=="ONLINE"&&!ModemOwned())
    throw std::runtime_error("The modem is already running outside AERA mobile data; reboot recovery first");
  Log("Loading the four RMNET modules (no network routes changed)");
  Module("rmnet_ctl");Module("rmnet_core");Module("rmnet_offload");Module("rmnet_shs");
  Log("Selecting the mounted /vendor/firmware_mnt/image modem firmware");
  PrepareFirmware();CheckCancelled();
  Log("Waiting for vendor RMTFS (14) and TFTP (4096) QRTR services");
  bool ready=false;
  for(int attempt=0;attempt<10&&!ready;++attempt) {
    CheckCancelled();
    bool rmt=false,tf=false;
    try {
      for(const auto &e:Discover(&cancel,true)) {
        rmt|=e.service==14;tf|=e.service==4096;
      }
    } catch(const std::exception &e) {
      CheckCancelled();
      if(attempt==9)Log(std::string("QRTR storage discovery: ")+e.what());
    }
    ready=rmt&&tf;
    if(!ready)Delay(200);
  }
  if(!ready)throw std::runtime_error("Vendor modem storage services are not ready");
  Log("QRTR RMTFS (14) and TFTP (4096) endpoints published");
  // Own the modem before the start request: even a partial start needs a
  // controlled stop before any global firmware lookup path is released.
  modem_owned=true;
  LimitRestartLevel();
  // Odin's boot trigger node only boots the ADSP, which is already online, so
  // the MSS PIL start has to come from modem_loader.ko: its module_init queues
  // subsystem_get_with_fwname("modem","modem") on a workqueue. The firmware
  // lookup path is already selected above, before the firmware is requested.
  Log("Loading modem_loader to start the MSS subsystem");
  try {
    Module("modem_loader");
  } catch(const std::exception &e) {
    Log(std::string("No modem loader module; writing the boot trigger instead: ")+e.what());
    if(!Write(kBootTrigger,"1"))throw std::runtime_error("Cannot start the modem");
  }
  // Snapshot taken after the start request so that any later increase is a
  // restart of the firmware this process just booted, not the boot itself.
  PersistentModem().crash_count_at_start=Read(modem+"/crash_count");
}
// Verify LTE service before using a WDS session when legacy NAS reports detached.
void Session::Connect(const std::string &apn,int subscription) {
  Phase("starting","Preparing the mobile modem");
  ConnectData(apn,subscription);
}
void Session::StopChild(pid_t &pid) {
  if(pid<=0)return;
  kill(pid,SIGTERM);
  for(int i=0;i<40;++i) {
    int result=0;if(waitpid(pid,&result,WNOHANG)!=0){pid=-1;return;}
    std::this_thread::sleep_for(std::chrono::milliseconds(50));
  }
  kill(pid,SIGKILL);while(waitpid(pid,nullptr,0)<0&&errno==EINTR){}pid=-1;
}
// Ending a data call does exactly what Android's own data off does: Stop Network
// Interface (WDS 0x21) on the live handle, restore the resolver, delete the
// rmnet link. No QMI client is released - the dpm/wda/wds/nas/uim/dms clients
// belong to the persistent context, not to this Session - and no DMS or NAS
// message is sent, so the subscription binding survives the toggle and the modem
// never leaves registration.
void Session::Stop() {
  network_stop.store(true);
  if(network_worker.joinable())network_worker.join();
  if(wds&&handle) {
    try{Bytes payload;Tlv(payload,1,Words({handle}));wds->Call(0x21,payload,5);}catch(const std::exception &e){fprintf(stderr,"Stop data: %s\n",e.what());}
    handle=0;
  }
  RestoreDns();
  if(link_owned){Ip({"link","del",kInterface},false);link_owned=false;}
  if(modem_owned) {
    // Turning mobile data off ends the data call only: the modem and the IPA
    // firmware stay ONLINE, as Android's own switch behaves. The boot trigger
    // node is not a modem stop on odin - writing 0 to it stops the ADSP
    // (subsys6 has been seen going ONLINE -> OFFLINE that way) - and subsys8
    // is read-only, so there is no shutdown to request and no OFFLINE to wait
    // for.
    Log("Leaving the modem and IPA firmware ONLINE (data call only)");
    modem_owned=false;
  }
  lease.reset();
}
void Session::ConnectData(const std::string &apn,int subscription) {
  try {
    ConnectDataSteps(apn,subscription);
  }catch(const std::exception &e) {
    // The worker overwrites status["message"] with its teardown phase, so the
    // real failure reason has to reach provider.log before the stack unwinds.
    Log(std::string("Cellular data setup failed: ")+e.what());
    // A start that failed before PIL reported ONLINE never reached the restore in
    // BringUp(); this is what keeps a failed bring-up from holding the firmware
    // lookup path, and it is a no-op once that restore has run.
    try { RestoreFirmwarePath(); }
    catch(const std::exception &restore) {
      Log(std::string("Firmware lookup path restore failed: ")+restore.what());
    }
    throw;
  }
}
void Session::Adopt() {
  ModemContext &context=PersistentModem();
  dpm=context.dpm.get();wda=context.wda.get();wds=context.wds.get();nas=context.nas.get();
}
// Must run before the persistent context is reset: these pointers name its
// clients, and Stop() must not touch a client that no longer exists.
void Session::Forget() { dpm=wda=wds=nas=nullptr;handle=0; }
// Two lifetimes, as Android's own switch has them. The clients that bring the
// modem up live in the persistent context for the whole process, so tearing a
// data call down cannot release the NAS client whose subscription binding keeps
// the modem registered; only the data path below is built per connect.
void Session::ConnectDataSteps(const std::string &apn,int subscription) {
  Log("Starting cellular data session");
  const ModemContext &context=PersistentModem();
  // The data-call-only fast path needs a context this process filled, a modem
  // that is still ONLINE, and a subscription the context is already bound to. An
  // explicit subscription that differs from the bound one is a SIM change, and
  // that takes the full bring-up.
  const bool fast=context.open&&Read(ModemPath()+"/state")=="ONLINE"&&
                  (subscription==0||subscription==context.subscription);
  if(fast) {
    Log("Data-call-only fast path: this process already brought the modem up this boot; "
        "skipping DMS online, UIM bring-up, the NAS 0x45 subscription bind and the registration wait");
    AcquireLease();
    // StartModem() is what names the subsystem node and claims the modem for this
    // connect attempt; the fast path skips it, so both facts are adopted here.
    modem=ModemPath();
    modem_owned=true;
    Adopt();
    {std::lock_guard<std::mutex> lock(state_mutex);
      status["active_subscription"]=context.subscription;
      status["sim_slot"]=context.sim_slot;status["sim_id"]=context.sim_id;
      status["sim_state"]=context.sim_state;SaveLocked();}
    LogRegistration();
  } else {
    if(context.open)
      Log("Rebuilding the persistent modem context: the modem is not ONLINE or the SIM selection changed");
    BringUp(subscription);
    Adopt();
  }
  DataPath(apn);
}
// Read-only probe for the fast path: Android never re-initiates registration on
// a data toggle because it never left, so this only reports what it finds.
void Session::LogRegistration() {
  std::string summary="not reported";
  try {
    const auto serving=nas->Call(0x24,{},4,&cancel);
    const auto &system=Field(serving,1);
    summary="registration="+std::to_string(system.empty()?255:system[0])+
            " packet="+std::to_string(system.size()>2?system[2]:255);
  }catch(const QmiError &error) {
    CheckCancelled();
    summary="QMI NAS error "+std::to_string(error.code);
  }catch(const std::exception &error) {
    CheckCancelled();
    summary=std::string("unavailable: ")+error.what();
  }
  Log("Fast path NAS "+summary+" (logged, not waited on)");
}
// The first connect of the process, or one after a SIM change: start (or take
// over) the modem and create every client once. The order is the pre-existing
// bring-up; the clients land in the persistent context instead of the Session.
void Session::BringUp(int subscription) {
  ModemContext &context=PersistentModem();
  if(context.open) { Forget();ResetModemContext(); }
  {
    // A bring-up is what a SIM change and a subscription change go through, so
    // the cell the previous one saw cannot be published any more: its PLMN and
    // its RAT are dropped rather than carried into the new registration.
    std::lock_guard<std::mutex> lock(state_mutex);
    ResetServingCell();
    status.removeMember("plmn");status["technology"]="";
  }
  // A connect later in the same boot finds the modem already ONLINE, and the
  // ownership gate below refuses a modem another boot started, so this is what
  // separates "brought up by this connect" from "already up in this boot".
  const bool already_online=Read(ModemPath()+"/state")=="ONLINE";
  StartModem();
  bool running=false;
  for(int i=0;i<80;++i) {
    CheckCancelled();CheckHelpers();
    const auto state=Read(modem+"/state");
    if(state=="ONLINE") {running=true;break;}
    // On odin an unstarted PIL subsystem reports OFFLINING, not OFFLINE, and
    // it stays there between the boot trigger and the ONLINE transition; both
    // values mean "still coming up", so keep waiting on either.
    if(state!="OFFLINE"&&state!="OFFLINING")
      throw std::runtime_error("MSS is in an unexpected state during startup: "+state);
    Delay(250);
  }
  // The modem has loaded its own firmware by the time PIL reports ONLINE, so the
  // global lookup path is released here, before the QMI discovery, the UIM
  // bring-up, the data call and the teardown, which all run with the loader
  // searching /etc/firmware again. Restored before the timeout check as well, so
  // that a modem which never comes up cannot leave the knob overridden either.
  RestoreFirmwarePath();
  if(!running)throw std::runtime_error("Modem startup timed out");
  // Bring-up succeeded: this boot owns the modem from here on. The state is
  // ONLINE and stays so, so only this record lets the next connect in the same
  // boot through the ownership gate.
  OwnModem();
  Log("MSS running; discovering QMI DMS/NAS/WDS/UIM/WDA/DPM");
  std::vector<Endpoint> endpoints;Endpoint nase;
  bool found=false;
  // The modem registers DMS/NAS/WDS/UIM only after the MSS firmware is fully
  // loaded, which can take well over 12s after PIL reports ONLINE.
  const int max_discovery_attempts=60;
  int attempt=0;
  for(;attempt<max_discovery_attempts&&!found;++attempt) {
    CheckCancelled();CheckHelpers();
    try {
      endpoints=Discover(&cancel);
      nase=Find(endpoints,3);
      for(uint32_t service:{1u,2u,11u,26u,47u})Find(endpoints,service,nase.node);
      found=true;
    }catch(const std::exception &e) {
      // Never fail silently: Find() names the missing service id, and the
      // published endpoint count separates "no QRTR answer yet" from "the
      // modem answered but never registered that service".
      Log("Modem QMI discovery attempt "+std::to_string(attempt+1)+"/"+
                  std::to_string(max_discovery_attempts)+" failed: "+e.what()+
                  " (published QRTR endpoints: "+std::to_string(endpoints.size())+")");
      CheckCancelled();if(attempt==max_discovery_attempts-1)throw;
      Delay(1000);
    }
  }
  if(!found)throw std::runtime_error("Modem QMI data services unavailable");
  Log("Modem QMI services ready on attempt "+std::to_string(attempt)+"/"+
              std::to_string(max_discovery_attempts)+" ("+
              std::to_string(endpoints.size())+" endpoints)");
  context.dms=std::make_unique<QmiClient>(Client(Find(endpoints,2,nase.node)));
  QmiClient &dms=*context.dms;
  Bytes online;Tlv(online,1,{0});
  // Setting the operating mode restarts network selection, so a modem this boot
  // already brought ONLINE is only asked what its mode is: Get Operating Mode
  // (0x2d) is read-only, and its Mode TLV 0x01 (qmi-service-dms.json:463) is the
  // value Set Operating Mode takes. Mode 0 is the online mode set below; any
  // other answer, or none, falls through to the set.
  bool online_mode=false;
  if(already_online) {
    try {
      const auto mode=dms.Call(0x2d,{},8,&cancel);
      const auto &value=Field(mode,1);
      online_mode=value.size()==1&&value[0]==0;
      Log("DMS operating mode query: "+(value.empty()?std::string("not reported"):
                  online_mode?"online":"not online"));
    }catch(const std::exception &error) {
      CheckCancelled();
      Log(std::string("DMS operating mode query failed: ")+error.what());
    }
  }
  // DEVICE_NOT_READY (52) on the set-ONLINE request is transient: the field
  // run that failed here succeeded a moment later, so retry it a few times
  // instead of abandoning the whole bring-up on one early answer.
  for(int online_attempt=0;!online_mode;++online_attempt) {
    try { dms.Call(0x2e,online,12,&cancel);break; }
    catch(const QmiError &error) {
      if(error.code!=52||online_attempt==5)throw;
      Log("DMS online request not ready (error 52); retrying "+
                  std::to_string(online_attempt+1)+"/5");
      Delay(1000);
    }
  }
  Log(online_mode?"DMS already online; operating mode left unchanged":
                  "DMS online request succeeded");
  context.nas=std::make_unique<QmiClient>(Client(nase));
  context.wds=std::make_unique<QmiClient>(Client(Find(endpoints,1,nase.node)));
  const auto uime=Find(endpoints,11,nase.node);
  context.uim=std::make_unique<QmiClient>(Client(uime));
  Adopt();
  Phase("initializing","Preparing the selected SIM");
  const int selected_subscription=WaitForSim(*context.uim,subscription);
  int selected_physical_slot=0;
  {
    std::lock_guard<std::mutex> lock(state_mutex);
    selected_physical_slot=status.get("sim_slot",0).asInt();
    status["active_subscription"]=selected_subscription;
    context.sim_slot=selected_physical_slot;
    context.sim_id=status.get("sim_id","").asString();
    context.sim_state=status.get("sim_state","").asString();
    SaveLocked();
  }
  context.subscription=selected_subscription;
  Log("UIM ready: logical subscription "+std::to_string(selected_subscription)+
              ", physical SIM slot "+std::to_string(selected_physical_slot));
  Log("Binding WDS and NAS to selected subscription");
  BindSubscription(selected_subscription);
  Log("Waiting for packet-service registration");
  Phase("registering","Checking carrier LTE service");
  bool attached=false,registration_denied=false;
  // A connect later in the same boot can wait far longer than the first one,
  // and the teardown ends the data call only, so nothing here rebuilds the
  // modem. Poll for 15s, re-drive the subscription binding once, and poll for
  // another 15s before failing the connect.
  const int max_attempts=20;
  // One poll budget, shared so the experimental re-poll below uses exactly the
  // same cadence and NAS interpretation as the established rounds. `label` names
  // the phase and `base`/`total` continue the attempt numbering across rounds.
  auto poll=[&](const std::string &label,int base,int total) {
    for(int attempt=0;attempt<max_attempts&&!attached;++attempt) {
      CheckCancelled();CheckHelpers();
      std::string nas_summary="serving-system query unavailable";
      try {
        auto serving=nas->Call(0x24,{},4,&cancel);
        const auto &system=Field(serving,1);
        attached=system.size()>=3&&system[0]==1&&system[2]==1;
        registration_denied=system.size()>=1&&system[0]==3;
        nas_summary="registration="+std::to_string(system.empty()?255:system[0])+
                    " packet="+std::to_string(system.size()>2?system[2]:255);
      }catch(const QmiError &error) {
        if(error.code!=74)throw;
        CheckCancelled();
        nas_summary="QMI NAS temporarily not ready (error 74)";
      }
      if(registration_denied)throw std::runtime_error("NAS explicitly reports registration denied");
      if(!attached) {
        if(attempt==0||attempt%10==9) {
          Log(label+" (attempt "+std::to_string(base+attempt+1)+"/"+
                      std::to_string(total)+"): "+nas_summary);
        }
        Delay(750);
      }
    }
  };
  for(int round=0;round<2&&!attached;++round) {
    if(round) {
      // Workaround, not a rebuild: re-binding is the only step this daemon owns
      // that names the subscription again without restarting the modem.
      Log("NAS still reports detached after "+std::to_string(max_attempts*750/1000)+
                  "s; re-binding the selected subscription");
      try { BindSubscription(selected_subscription); }
      catch(const std::exception &error) {
        CheckCancelled();
        Log(std::string("Subscription re-bind failed: ")+error.what());
      }
    }
    poll("Awaiting NAS registration",round*max_attempts,2*max_attempts);
  }
  // EXPERIMENT (kRegisterModeCycle), not established behaviour: on odin the
  // modem does not re-register after a data-call teardown, while the first
  // connect of a boot gets a free "restart network selection" from the DMS Set
  // Operating Mode (0x2e) request above - a later connect skips it because the
  // modem is already ONLINE. With "1" in kRegisterModeCycle, a registration
  // timeout re-issues that nudge exactly once, then polls one more budget. With
  // the file absent or any other content, this block does nothing at all and the
  // failure path below is unchanged.
  // kRegisterModeCycle is compared on its trimmed contents: "1" enables.
  const auto trimmed=[](std::string text) {
    const auto space=[](char c){return c==' '||c=='\t'||c=='\r'||c=='\n';};
    while(!text.empty()&&space(text.back()))text.pop_back();
    size_t begin=0;while(begin<text.size()&&space(text[begin]))++begin;
    return text.substr(begin);
  };
  if(!attached&&trimmed(Read(kRegisterModeCycle,16))=="1") {
    Log("EXPERIMENT register-mode-cycle: NAS detached after the poll budget; cycling DMS operating mode");
    try {
      Bytes low_power;Tlv(low_power,1,{1});
      dms.Call(0x2e,low_power,12,&cancel);
      Log("EXPERIMENT register-mode-cycle: DMS operating mode 1 (low power) set");
    }catch(const std::exception &error) {
      // Never abandon the cycle on one refused step: mode 0 is still sent, so a
      // half-applied cycle cannot leave the modem in low power.
      CheckCancelled();
      Log(std::string("EXPERIMENT register-mode-cycle: DMS operating mode 1 (low power) failed: ")+error.what());
    }
    Delay(1000);
    try {
      dms.Call(0x2e,online,12,&cancel);
      Log("EXPERIMENT register-mode-cycle: DMS operating mode 0 (online) set");
    }catch(const std::exception &error) {
      CheckCancelled();
      Log(std::string("EXPERIMENT register-mode-cycle: DMS operating mode 0 (online) failed: ")+error.what());
    }
    poll("EXPERIMENT register-mode-cycle: awaiting NAS registration",2*max_attempts,3*max_attempts);
    Log(attached?"EXPERIMENT register-mode-cycle: NAS reports registered packet service":
                  "EXPERIMENT register-mode-cycle: NAS still reports detached");
  }
  if(attached)Log("NAS reports registered packet service");
  else {
    Log("Legacy NAS reports detached; checking current LTE service");
    if(!LteServiceAvailable())
      throw std::runtime_error("Carrier LTE service is unavailable or restricted");
    Log("LTE service confirmed; configuring IPA data channel");
  }
  if(!if_nametoindex("rmnet_ipa0"))
    throw std::runtime_error("rmnet_ipa0 is absent after RMNET module loading");
  Log("Querying IPA endpoint");
  const auto endpoint=Ipa({3,0,0,0,0,0});
  const auto pipes=Ipa({0x10,0,0,0,0,0});
  Log("IPA endpoint ready (measured "+std::to_string(endpoint[1])+"/"+
      std::to_string(pipes[1])+"/"+std::to_string(pipes[2])+")");
  context.dpm=std::make_unique<QmiClient>(Client(Find(endpoints,47,nase.node)));
  dpm=context.dpm.get();
  // Odin's IPA hardware line uses the device-measured endpoint 1 and pipes
  // 2/20 (ipa_query 3 / 0x10 on the MIX 4), unlike peridot's live queries.
  Bytes hardware{1};Append(hardware,Words({4,context.endpoint,context.pipes1,context.pipes2}));
  Bytes dpm_request;Tlv(dpm_request,0x11,hardware);
  Log("Opening DPM hardware data port");
  dpm->Call(0x20,dpm_request,12,&cancel);
  Log("DPM open-data-port succeeded");
  context.wda=std::make_unique<QmiClient>(Client(Find(endpoints,26,nase.node)));
  wda=context.wda.get();
  Bytes format;Tlv(format,0x10,{0});
  for(const auto &v:std::vector<std::pair<uint8_t,uint32_t>>{
        {0x11,2},{0x12,9},{0x13,9},{0x15,32},{0x16,16384},{0x1b,32},{0x1c,16384}})
    Tlv(format,v.first,Words({v.second}));
  Tlv(format,0x17,Words({4,context.endpoint}));
  Log("Negotiating WDA QMAP data format");
  const auto negotiated=wda->Call(0x20,format,12,&cancel);
  for(uint8_t tag:{0x11,0x12,0x13}) {
    const auto &value=Field(negotiated,tag);
    if(value.size()!=4||U32(value.data())!=(tag==0x11?2u:9u))
      throw std::runtime_error("WDA returned an incompatible data format");
  }
  Log("WDA data-format negotiation succeeded");
  // WDS 0x00a2 is not sent here: it binds the IPA endpoint and mux to *this*
  // call, Android's data-ON re-issues it per call on its persistent WDS client,
  // and DataPath() below is where a data call is set up.
  context.open=true;
  Log("Persistent modem context ready; a later connect uses the data path only");
}
// The per-call data path: what a connect and a disconnect actually manipulate.
// No DMS message, no NAS message, no client created or released, no wait for a
// registration that never left.
void Session::DataPath(const std::string &apn) {
  Log("Binding WDS to the selected subscription for this data call");
  BindDataSubscription(PersistentModem().subscription);
  // The other WDS half of the call: 0x00a2 binds the IPA data endpoint and mux 1
  // for this call only. It belongs here rather than in bring-up because Android's
  // own data-ON re-issues it per call while DPM 0x20 (hardware data port) and
  // WDA 0x20 (QMAP format) are done once by the RIL, and because a reconnect that
  // skips it leaves the IPA ioctls below programming a mux the call never bound.
  const auto endpoint=PersistentModem().endpoint;
  Bytes binding;Tlv(binding,0x10,Words({4,endpoint}));Tlv(binding,0x11,{1});
  Log("Binding WDS to IPA data endpoint "+std::to_string(endpoint)+" and mux 1 for this data call");
  wds->Call(0xa2,binding,12,&cancel);
  Log("WDS endpoint binding succeeded");
  Bytes family;Tlv(family,1,{4});wds->Call(0x4d,family,12,&cancel);
  Log("WDS IPv4 selection succeeded");
  std::string effective_apn=apn,apn_layer,apn_origin;
  if(!effective_apn.empty()) {
    apn_layer="layer 0: APN supplied in AERA mobile-data settings";apn_origin="settings";
  }
  if(effective_apn.empty()) {
    // The APN belongs to the inserted SIM, so it has to come from the modem
    // instead of a hardcoded name. The profile store alone is not enough: on
    // this device it holds no internet profile at all, and the only profile
    // that parses is the IMS one, so dialling it connects without carrying a
    // single inbound packet. Get Default Settings (0x2c) is the modem's own
    // answer for the current subscription and is asked first; the profile store
    // (0x2a/0x2b) is the fallback. WDS 0x85 is a vendor extension the QMI IDL
    // does not define and that answers nothing here, and the APN is output TLV
    // 0x14 "APN Name" (qmi-service-wds.json:72) in both routes. Never use an
    // arbitrary unvalidated modem string in a QMI request.
    const auto hex=[&](const Bytes &value) {
      static const char digits[]="0123456789abcdef";std::string out;
      for(uint8_t byte:value){out+=digits[byte>>4];out+=digits[byte&15];}
      return out;
    };
    // IMS/VoLTE, MMS, XCAP and emergency profiles carry no internet traffic: a
    // data call on one reports connected and then drops every packet.
    const auto dedicated=[&](const std::string &name) {
      std::string upper;
      for(char c:name)upper+=(c>='a'&&c<='z')?static_cast<char>(c-'a'+'A'):c;
      for(const char *head:{"IMS","MMS","XCAP","SOS"}) {
        const std::string prefix(head);
        if(upper==prefix||upper.rfind(prefix+".",0)==0)return true;
      }
      return false;
    };
    // Judge one APN Name TLV and keep it when it is usable. Everything from the
    // first '@' is the realm the modem appends (ctnet@mycdma.cn is dialled as
    // ctnet), so it is stripped before the charset check rejects the '@'.
    const auto adopt=[&](const std::string &label,const std::string &origin,
                         const Bytes &value) {
      std::string raw(value.begin(),value.end());
      // QMI strings end in a NUL; it is part of the wire form, not the name.
      while(!raw.empty()&&raw.back()==0)raw.pop_back();
      std::string printable=raw;
      for(char &c:printable)if(c<32||c>126)c='.';
      const auto realm=raw.find('@');
      const std::string name=realm==std::string::npos?raw:raw.substr(0,realm);
      std::string verdict;
      if(raw.empty())verdict="empty";
      else if(name.empty())verdict="nothing before @";
      else if(name.size()>100)verdict="longer than 100 bytes";
      else if(name.find_first_not_of("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.-_")!=std::string::npos)
        verdict="characters outside [A-Za-z0-9.-_]";
      else if(dedicated(name))verdict="dedicated IMS/MMS/XCAP/SOS profile";
      else verdict="valid";
      // Log the raw candidate before judging it: status.json only ever holds
      // a value that survived validation, so a rejected candidate is
      // invisible there.
      Log(label+" APN Name: "+std::to_string(value.size())+" bytes, hex "+
                  hex(value)+", text \""+printable+"\", after @ strip \""+name+"\"");
      Log(label+" APN verdict: "+verdict);
      std::lock_guard<std::mutex> lock(state_mutex);
      status["apn_candidate"]=label;
      status["apn_candidate_hex"]=hex(value);
      status["apn_candidate_length"]=static_cast<unsigned>(value.size());
      status["apn_candidate_verdict"]=verdict;
      if(verdict=="valid") {
        effective_apn=name;apn_layer=label;apn_origin=origin;
        status["effective_apn"]=effective_apn;status["apn_source"]=apn_origin;
      }
      SaveLocked();
    };
    // Get Default Settings takes Profile Type as input TLV 0x01
    // (qmi-service-wds.json:1464). The values of QmiWdsProfileType are not in
    // this IDL set, so ask with no type first - the TLV may be optional and the
    // modem then answers for the current subscription, which is exactly what
    // the inserted SIM needs - and then with the three values the documented
    // name covers.
    for(int attempt=0;attempt<4&&effective_apn.empty();++attempt) {
      const std::string label="layer 1: WDS 0x002c "+(attempt==0?
          std::string("without a profile type"):
          "profile type "+std::to_string(attempt-1));
      Bytes request;
      if(attempt)Tlv(request,0x01,Bytes{static_cast<uint8_t>(attempt-1)});
      try {
        const auto reply=wds->Call(0x2c,request,5,&cancel);
        adopt(label,"default settings",Field(reply,0x14));
      }catch(const std::exception &error) {
        // No answer is not a failure; it only leaves no candidate behind.
        CheckCancelled();
        Log(label+" failed: "+error.what());
      }
    }
    struct Profile { uint8_t type=0,index=0;std::string name; };
    std::vector<Profile> profiles;
    // The profile type is not enumerated in the local IDL; the one that carried
    // this carrier's APN when read on the device was type 1, so ask that type
    // first and then the other 3GPP family type, so a different SIM resolves too.
    for(uint8_t type:{1,0}) {
      if(!effective_apn.empty())break;
      profiles.clear();
      Bytes list;Tlv(list,0x10,{type});
      try {
        const auto reply=wds->Call(0x2a,list,5,&cancel);
        const auto &value=Field(reply,0x01);
        Log("WDS profile list type "+std::to_string(type)+" returned "+
                    std::to_string(value.size())+" bytes");
        // Each entry is {Profile Type, Profile Index, NUL-terminated Profile
        // Name}; a list framed differently stops here rather than yielding
        // invented indexes.
        for(size_t offset=0;offset+1<value.size();) {
          const auto end=std::find(value.begin()+offset+2,value.end(),0);
          if(end==value.end())break;
          profiles.push_back({value[offset],value[offset+1],
                              std::string(value.begin()+offset+2,end)});
          offset=static_cast<size_t>(end-value.begin())+1;
        }
      }catch(const std::exception &error) {
        // No list is not a failure; it only leaves no candidate behind.
        CheckCancelled();
        Log("WDS profile list type "+std::to_string(type)+" failed: "+error.what());
      }
      for(const auto &profile:profiles) {
        if(!effective_apn.empty())break;
        // Skip a dedicated profile by name before reading it: the store on this
        // device advertises an IMS profile that would otherwise be dialled.
        if(dedicated(profile.name)) {
          Log("WDS profile type "+std::to_string(profile.type)+" index "+
                      std::to_string(profile.index)+" name \""+profile.name+
                      "\" skipped: dedicated IMS/MMS/XCAP/SOS profile");
          continue;
        }
        try {
          Bytes request;Tlv(request,0x01,Bytes{profile.type,profile.index});
          const auto reply=wds->Call(0x2b,request,5,&cancel);
          adopt("layer 2: WDS 0x002b type "+std::to_string(profile.type)+
                " index "+std::to_string(profile.index),"profile",Field(reply,0x14));
        }catch(const std::exception &error) {
          CheckCancelled();
          Log("WDS profile type "+std::to_string(profile.type)+" index "+
                      std::to_string(profile.index)+" failed: "+error.what());
        }
      }
    }
    if(effective_apn.empty())
      throw std::runtime_error("Enter the carrier APN in AERA mobile-data settings");
  }
  {
    std::lock_guard<std::mutex> lock(state_mutex);
    status["effective_apn"]=effective_apn;
    status["apn_resolution"]=apn_layer;
    status["apn_source"]=apn_origin;
    SaveLocked();
  }
  Phase("connecting","Establishing the cellular data session");
  Bytes start;Tlv(start,0x14,Bytes(effective_apn.begin(),effective_apn.end()));Tlv(start,0x19,{4});
  Log("Starting IPv4 data session");
  const auto reply=wds->Call(0x20,start,45,&cancel);
  const auto &session_handle=Field(reply,1);
  if(session_handle.size()!=4)throw std::runtime_error("WDS returned no data handle");
  handle=U32(session_handle.data());
  Log("WDS returned a live data-session handle");
  const auto link_state=wds->Call(0x22,{},4,&cancel);
  if(Field(link_state,1).empty()||Field(link_state,1)[0]!=2)
    throw std::runtime_error("WDS data session is not connected");
  Log("WDS packet-service state is connected");
  Bytes settings_request;Tlv(settings_request,0x10,Words({0x2310}));
  const auto settings=wds->Call(0x2d,settings_request,12,&cancel);
  const auto address=Address(settings,0x1e);
  const auto gateway=Address(settings,0x20);
  const auto netmask=Address(settings,0x21);
  dns1=Address(settings,0x15);dns2=Address(settings,0x16);
  if(address.empty()||gateway.empty()||netmask.empty()||dns1.empty()||dns1=="0.0.0.0")
    throw std::runtime_error("WDS returned incomplete IPv4 parameters");
  int mtu=1500;const auto &mtu_field=Field(settings,0x29);
  if(mtu_field.size()==4)mtu=U32(mtu_field.data());
  if(mtu<576||mtu>9000)throw std::runtime_error("Invalid cellular MTU");
  if(dns2.empty()||dns2=="0.0.0.0")dns2=dns1;
  Log("Received IPv4 configuration");
  Log("Creating RMNET interface");
  CreateLink();link_owned=true;
  Ip({"link","set","rmnet_ipa0","up"});
  Ip({"link","set",kInterface,"mtu",std::to_string(mtu),"up"});
  Ip({"addr","add",address+"/"+std::to_string(Prefix(netmask)),"dev",kInterface});
  Log("RMNET interface and IPv4 address configured");
  Log("Completing kernel IPA data-channel configuration");
  // Ipa() returns the same words after the ioctl, so the driver echoes back
  // whatever it actually took; log them instead of assuming the request stuck.
  const auto aggregation=Ipa({6,0x1e,0,0,0,0});
  const auto formats=Ipa({7,0x3e,16384,32,0,0});
  IpaData channel{};channel[0]=5;channel[1]=1;
  memcpy(&channel[2],kInterface,strlen(kInterface)+1);
  const auto registered=Ipa(channel);
  Log("IPA data channel programmed (aggregation "+std::to_string(aggregation[1])+"/"+
      std::to_string(formats[1])+", mux "+std::to_string(registered[1])+")");
  // Prefer Wi-Fi while retaining the cellular route for fallback.
  Ip({"route","add","default","via",gateway,"dev",kInterface,"metric","30000"});
  Dns();
  {std::lock_guard<std::mutex> lock(state_mutex);
    status["connected"]=true;status["interface"]=kInterface;
    status["address"]=address;status["gateway"]=gateway;
    status["dns1"]=dns1;status["dns2"]=dns2;status["mtu"]=mtu;
    status["technology"]="4G";SaveLocked();}
  established=true;
  Phase("connected","Mobile data connected");
  Log("Cellular connected; Wi-Fi remains preferred");
  WatchNetwork();
  while(!cancel.load()) {
    {std::lock_guard<std::mutex> lock(network_mutex);
      if(!network_error.empty())throw std::runtime_error(network_error);}
    CheckHelpers();
    // The one place the daemon watches the modem leave ONLINE: give up the
    // record so a later session never claims a modem it did not start, and drop
    // the persistent context because its clients died with the firmware.
    if(Read(modem+"/state")!="ONLINE") {
      DisownModem();Forget();ResetModemContext();
      throw std::runtime_error("The modem stopped");
    }
    const auto current=wds->Call(0x22,{},4,&cancel);
    if(Field(current,1).empty()||Field(current,1)[0]!=2)
      throw std::runtime_error("Mobile data bearer disconnected");
    SignalSample(&cancel);
    Delay(2500);
  }
  return;

}

}
