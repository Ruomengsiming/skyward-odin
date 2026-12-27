/* SPDX-License-Identifier: Apache-2.0 */
#pragma once
#include "runtime.hpp"

namespace aera::mobile::peridot {
struct Session {
  Fd lease;
  // These name the persistent modem context's clients (PersistentModem()). The
  // Session never owns or closes them, so tearing a data call down cannot
  // release the NAS client and the subscription binding it carries.
  QmiClient *dpm=nullptr,*wda=nullptr,*wds=nullptr,*nas=nullptr;
  std::string modem,firmware,firmware_mount,old_firmware_path,old_resolv,own_resolv,dns1,dns2;
  std::array<std::string,2> old_dns;
  pid_t rmtfs=-1,tftp=-1;
  bool modem_owned=false,link_owned=false,firmware_mounted=false,dns_owned=false,firmware_path_changed=false;
  bool old_resolv_exists=false;
  bool established=false;
  std::thread network_worker;
  std::atomic<bool> network_stop{false};
  std::mutex network_mutex;
  std::string network_error;
  uint32_t handle=0;

  ~Session();
  void Connect(const std::string &apn,int subscription);
  void Stop();
  // The same read-only NAS measurement the connected loop takes, sampled while
  // no data call exists, so bars/signal_dbm/signal_valid are meaningful whenever
  // the modem is up. Only one caller at a time: the idle sampler is stopped
  // before a connect's data path begins. Throws on a failed sample; the caller
  // keeps the last value.
  void SampleIdleSignal();

 private:
  std::map<unsigned,std::string> SimIdentities(QmiClient &uim);
  int WaitForSim(QmiClient &uim,int subscription);
  pid_t Spawn(const std::string &name,const std::vector<std::string> &arguments);
  bool Alive(pid_t pid);
  void CheckHelpers();
  QmiClient Client(const Endpoint &endpoint);
  void PrepareFirmware();
  void RestoreFirmwarePath();
  Endpoint Find(const std::vector<Endpoint> &endpoints,uint32_t service,uint32_t node=UINT32_MAX);
  void Dns();
  void RestoreDns();
  void WatchNetwork();
  // `stop` is the data call's cancel flag for the connected loop, and nullptr for
  // the idle sampler: the process-wide flag means "the data call is over" and
  // stays set for the whole idle period, so it cannot cancel an idle sample, and
  // a failed idle sample is not a cancel either.
  void SignalSample(const std::atomic<bool> *stop);
  bool LteServiceAvailable();
  void BindSubscription(int subscription);
  void BindDataSubscription(int subscription);
  void StartModem();
  void AcquireLease();
  void Adopt();
  void Forget();
  void LimitRestartLevel();
  bool SetRestartLevel(const std::string &node);
  void StopChild(pid_t &pid);
  void ConnectData(const std::string &apn,int subscription);
  void ConnectDataSteps(const std::string &apn,int subscription);
  void BringUp(int subscription);
  void DataPath(const std::string &apn);
  void LogRegistration();
};
}
