/* SPDX-License-Identifier: Apache-2.0 */
#pragma once

#include "aera_mobile/client.hpp"
#include "qmi.hpp"
#include "nr.hpp"
#include "sim.hpp"
#include <openssl/sha.h>
#include <arpa/inet.h>
#include <dirent.h>
#include <linux/if_link.h>
#include <linux/netlink.h>
#include <linux/rtnetlink.h>
#include <net/if.h>
#include <sys/ioctl.h>
#include <sys/file.h>
#include <sys/un.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <cutils/properties.h>
#include <json/json.h>
#include <array>
#include <atomic>
#include <fcntl.h>
#include <unistd.h>
#include <cerrno>
#include <string>
#include <map>
#include <vector>
#include <condition_variable>
#include <fstream>
#include <memory>
#include <mutex>
#include <sstream>
#include <thread>
#include <csignal>

namespace aera::mobile::peridot {
inline constexpr const char *kDirectory="/tmp/aera-cellular";
// Names the boot id that brought the modem up, so a session built later in the
// same boot can tell its own ONLINE modem from one it did not start. tmpfs, so
// it survives a daemon respawn within a boot and dies with a reboot.
inline constexpr const char *kModemOwner="/tmp/aera-cellular/modem-owner";
// Runtime A/B knobs, so a candidate can be swapped on the device without a
// rebuild. Both are read at connect time (a fresh Session is built per connect)
// and both fall back to a documented default when absent or unparsable.
// rmnet-flags: one line, two hexadecimal 32-bit values "flags mask" for
// IFLA_RMNET_FLAGS; default 0xbc000071 0xffffffff, the pair the .fixed build
// carried when downlink traffic still worked.
inline constexpr const char *kRmnetFlags="/tmp/aera-cellular/rmnet-flags";
// register-mode-cycle: contents "1" enables the (experimental) DMS operating
// mode cycle on registration timeout. Absent or anything else: no change.
inline constexpr const char *kRegisterModeCycle="/tmp/aera-cellular/register-mode-cycle";
// How often the idle signal sampler repeats the read-only NAS measurement while
// the modem is up and no data call exists, so bars/signal_dbm/signal_valid mean
// something with mobile data off. The connected loop keeps its own 2.5 s rate.
inline constexpr unsigned kIdleSignalPeriod=5000;
inline constexpr const char *kInterface="rmnet_aera";
inline constexpr const char *kHelperDirectory="/system/bin";
// Odin (SM8350 / Xiaomi MIX 4) platform constants. The modem is controlled
// through the msm_subsys device (not /sys/class/remoteproc, which is empty
// in both recovery and system), the firmware is already mounted by the
// recovery under /vendor/firmware_mnt/image, and the integrated MSS is
// started through the ADSP boot trigger.
inline constexpr const char *kSubsysModemPath="/sys/bus/msm_subsys/devices/subsys8";
inline constexpr const char *kFirmwarePath="/vendor/firmware_mnt/image";
// The firmware_class loader's global search path. The modem bring-up selects it
// and releases it again as soon as the modem reports ONLINE, so the window in
// which /etc/firmware is not searched stays as short as the modem start.
inline constexpr const char *kFirmwarePathKnob="/sys/module/firmware_class/parameters/path";
inline constexpr const char *kBootTrigger="/sys/kernel/boot_adsp/boot";
inline constexpr uint32_t kIpaEndpoint=1;
inline constexpr uint32_t kIpaPipes1=2;
inline constexpr uint32_t kIpaPipes2=20;

extern std::atomic<bool> cancel, exiting, working;
extern std::mutex state_mutex, completion_mutex;
extern std::condition_variable completion;
extern Json::Value status;
extern std::string pending_pin, pending_pin_request;
extern uint64_t pin_request_sequence;

void ClearPin(std::string &pin);
std::string SimIdentity(const Bytes &iccid);
std::string Read(const std::string &path,size_t maximum=16384);
bool Write(const std::string &path,const std::string &value,
           int flags=O_WRONLY,mode_t mode=0600);
void SaveLocked();
void Phase(const std::string &state,const std::string &message);
void Log(const std::string &message);
// Reads one A/B knob file at the moment it is used, so a candidate can be
// toggled on the device without a rebuild. Trimmed contents "1" means on;
// absent, empty or anything else means the default behaviour.
bool KnobOn(const char *path);
void ClearNrLocked();
void ClearConnectionLocked();
void CheckCancelled();
void Delay(unsigned milliseconds);
std::vector<std::string> Entries(const std::string &directory);
std::string ModemPath();
bool ModemOwned();
void OwnModem();
void DisownModem();
bool HasRmtfsUio();
std::string Capability();
int Run(const std::vector<std::string> &args);
void Ip(std::initializer_list<std::string> args,bool required=true);
void Module(const std::string &name);
// The modem-side context that outlives a data call. Android's own switch keeps
// its NAS client and its subscription binding alive across svc data
// disable/enable (the NAS client's transaction counter runs straight through the
// toggle), so releasing them makes the modem lose the binding and fall back to
// NAS registration=2, which is what made the second connect of a boot fail with
// "Carrier LTE service is unavailable or restricted". The clients that bring the
// modem up therefore belong to the process, not to a connect attempt, and only
// the per-call data path is created and destroyed per connect.
struct ModemContext {
  std::unique_ptr<QmiClient> dms,nas,uim,wds,wda,dpm;
  int subscription=0;
  // What bring-up found out about the selected SIM, so a connect that does not
  // ask UIM again can still report it instead of leaving the status blank.
  int sim_slot=0;
  std::string sim_id,sim_state;
  // The IPA endpoint and pipes the data channel is programmed with (see
  // kIpaEndpoint above), kept here so a later connect reuses what bring-up used.
  uint32_t endpoint=kIpaEndpoint,pipes1=kIpaPipes1,pipes2=kIpaPipes2;
  std::string crash_count_at_start;
  bool open=false;
};
ModemContext &PersistentModem();
void ResetModemContext();
// What the last sample read about the cell the modem is camped on. The PLMN and
// the RAT are facts about that cell, not about the data call: after a data
// toggle the NAS answers "detached, no serving cell" for a while although the
// cell has not changed, so the last reading is kept here, as Android keeps it,
// and published again by the next empty sample. Module-level for the same reason
// as the modem context above, and cleared by every bring-up, because a bring-up
// is where the SIM or the subscription may have changed. The level, the bars and
// signal_valid are measurements and are never carried over.
struct ServingCell {
  int plmn=0;
  std::string technology;
};
ServingCell &PersistentServingCell();
void ResetServingCell();
// The modem's own state files are the only place a firmware restart is visible;
// a request on a persistent client that fails names one here, so the caller is
// told about a restart instead of a slow answer.
void CheckModem(const std::string &crash_at_start);
using IpaData=std::array<uint32_t,6>;
IpaData Ipa(IpaData data);
Bytes Attribute(uint16_t type,const Bytes &value);
void Append(Bytes &a,const Bytes &b);
Bytes StringBytes(const std::string &s);
// IFLA_RMNET_FLAGS pair plus where it came from, for the connect-time log line.
struct RmnetFlags {
  uint32_t flags=0xbc000071u,mask=0xffffffffu;
  std::string source="default";
};
RmnetFlags ReadRmnetFlags();
void CreateLink();
std::string Address(const Values &v,uint8_t tag);
int Prefix(const std::string &netmask);
bool WifiConnected();
// Carrier only, regardless of address and default route: during a Wi-Fi
// association the carrier comes up first and DHCP answers later.
bool WifiCarrierUp();
}
