//! Mobile data: the connection a provider outside the recovery keeps up for
//! the pages, the SIM's PIN, and what the status bar shows of it.
//!
//! The provider owns the modem. The pages read the status file it keeps and
//! ask it for what they want done over its socket; they never open the modem
//! themselves, which a second dial on the same services cannot do beside it.

use super::*;

/// The mobile data the provider keeps, as its status file last told it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cellular {
    /// Whether the provider found what the phone needs for mobile data as it
    /// started. Without it there is nothing for the page to offer.
    pub available: bool,
    /// Whether a data call is asked for, up or not.
    pub enabled: bool,
    pub connected: bool,
    /// The phase the provider says it is in, and what it says of it in its
    /// own words.
    pub state: String,
    pub message: String,
    /// The modem's own state, as its subsystem keeps it, read beside the
    /// file: none where that cannot be read.
    pub modem: Option<String>,
    /// The signal in the provider's four bars and in dBm. It measures it
    /// whether a data call is up or not, so both can be there with the call
    /// down; a status from a provider that measured only while connected has
    /// them none, and `bars` is none as well where its measurement did not
    /// hold.
    pub bars: Option<i32>,
    pub dbm: Option<i32>,
    /// The serving network's PLMN, the operator's MCC and MNC as digits
    /// (`46011`), which is what the pages name the carrier by: the provider's
    /// own `operator` text is not valid UTF-8 on this modem and shows as
    /// mojibake, so it is not read at all. None where the provider reports
    /// none, which shows as no carrier rather than a guess.
    pub plmn: Option<String>,
    /// The name the SIM gives of the network it is of, out of its own EF_SPN,
    /// which is where a phone takes the carrier's name from: the PLMN says
    /// which network serves the call, and this says what that network calls
    /// itself, in the words the SIM was written with — so a network this
    /// build has no name for still shows as its own rather than as digits.
    /// Empty where the SIM holds no name and where what it holds is not a
    /// name at all, which the provider leaves out rather than writing
    /// mojibake, as it leaves out its own `operator` text.
    pub spn: String,
    /// The network the modem registered on, as the provider names it: empty
    /// while it names none, and left empty rather than guessed at.
    pub technology: String,
    /// The selected SIM's state in the provider's own words, and how many
    /// PIN attempts it has left.
    pub sim_state: String,
    pub pin_retries: Option<u32>,
    /// What a PIN is to be sent with: the request the provider waits on and
    /// the SIM it was asked of, both of which it turns down a PIN without.
    pub pin_request: String,
    pub sim_id: String,
    /// The APN the pages asked for, which is empty where they asked for none:
    /// the ordinary case, where the modem is asked for its own default
    /// settings and the SIM decides. Beside it, the APN the provider resolved
    /// and dials, and where that one came from, which the provider writes as
    /// `default settings` where the modem supplied it and `profile` where it
    /// read it off the SIM's own profile. All three are empty while nothing
    /// has been resolved yet, which is every call that is not up.
    pub apn: String,
    pub effective_apn: String,
    pub apn_source: String,
    /// The subscription the call is asked on, which the provider reports as
    /// the active one: this phone holds one SIM, and it is the first.
    pub subscription: u8,
    /// The address and the rest the data call was given, while it is up.
    pub link: Option<Link>,
    /// The boot the provider runs on and its process. A status one of an
    /// earlier boot left, or one whose process has gone, is not of this
    /// phone any more.
    pub boot_id: String,
    pub pid: u32,
}

/// How mobile data's bytes went between the last two readings of its
/// interface's counters: how many arrived and how many left each second, and
/// whether either way saw any at all, which the status bar lights its arrows
/// from and writes its figure from. Both counts are nought where nothing was
/// read, which is what the bar shows as the two arrows unlit and no figure,
/// and where the interface is new, whose counters start from nought.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flow {
    pub receiving: bool,
    pub sending: bool,
    pub rx: u64,
    pub tx: u64,
}

/// What the data call was given while it is up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Link {
    pub address: String,
    pub gateway: String,
    /// The name servers it was given, each once.
    pub dns: Vec<String>,
    pub mtu: Option<u32>,
    pub interface: String,
    pub apn: String,
}

impl Cellular {
    /// Whether this is the status of the provider running now: `boot` is the
    /// boot id the kernel gives this start, and `alive` whether the process
    /// the file names is still there.
    pub fn running(&self, boot: &str, alive: bool) -> bool {
        !self.boot_id.is_empty() && self.boot_id == boot && alive
    }

    /// How the connection stands, in the pages' words: none for a phase this
    /// build does not know, which the page shows as the provider wrote it
    /// rather than under a word of its own.
    pub fn standing(&self, l: Lang) -> Option<&'static str> {
        use texts::cellular as said;
        Some(l.pick(match self.state.as_str() {
            "off" => said::OFF,
            "connected" => said::CONNECTED,
            "stopping" => said::STOPPING,
            "waiting" => said::WAITING,
            "initializing" => said::INITIALIZING,
            "verifying_pin" => said::VERIFYING_PIN,
            "pin_required" => said::PIN_REQUIRED,
            "puk_required" => said::PUK_REQUIRED,
            "blocked" => said::BLOCKED,
            "absent" => said::ABSENT,
            "error" => said::FAILED,
            _ => return None,
        }))
    }

    /// Whether the SIM's PIN is what holds the call up.
    pub fn waiting_for_pin(&self) -> bool {
        self.enabled && !self.connected && self.state == "pin_required"
    }

    /// The carrier the pages name, which is the SIM's own answer where it has
    /// one and the network's digits where it has none: the name this build
    /// knows for the PLMN the provider read off the serving network, else the
    /// name the SIM gives of itself, else the PLMN's digits, which are what
    /// the network actually says rather than a guess at a carrier. None where
    /// the provider names no PLMN and the SIM names no network, which the
    /// pages leave unsaid.
    ///
    /// The order is the stock one and not the other way round: the name this
    /// build knows is the local one for the network that is serving the call,
    /// while a SIM's own name is what it was written with — the same SIM in a
    /// phone that roams would name its home network, and the PLMN would name
    /// the one it is on.
    pub fn carrier(&self, l: Lang) -> Option<&str> {
        if let Some(name) = self.plmn.as_deref().and_then(|plmn| fmt::carrier(l, plmn)) {
            return Some(name);
        }
        match self.spn.is_empty() {
            false => Some(&self.spn),
            true => self.plmn.as_deref(),
        }
    }

    /// Where the APN the call resolved came from, in the pages' words: the
    /// name the pages gave, which the provider dials as it stands; else the
    /// modem's own default settings, which is what an empty name asks for;
    /// else the SIM's own profile. None where nothing is resolved, which is
    /// where there is nothing to say of it.
    ///
    /// `saved` is the name the user last applied, which stands apart from what
    /// the provider reports because the provider clears what it resolved as a
    /// call is torn down: with mobile data off there is nothing resolved and
    /// yet the page knows which name the next call will be dialled on, and
    /// that name is the user's whatever the provider last said.
    pub fn apn_from(&self, saved: &str, l: Lang) -> Option<&'static str> {
        use texts::cellular as said;
        Some(l.pick(match (self.apn.is_empty() && saved.is_empty(), self.apn_source.as_str()) {
            (false, _) => said::APN_FROM_USER,
            (true, "default settings") => said::APN_FROM_MODEM,
            (true, "profile") => said::APN_FROM_PROFILE,
            (true, _) => return None,
        }))
    }

    /// The APN the mobile data page names: what the call resolved, while a call
    /// is up and the provider names one; else the name the user last applied,
    /// which is what the next call is dialled on even while no call is up to
    /// resolve anything, since the provider clears what it resolved as a call
    /// is torn down; and nothing where neither is known, which the page says in
    /// words of its own rather than standing as an empty value.
    pub fn apn_shown<'a>(&'a self, saved: &'a str) -> Option<&'a str> {
        match self.effective_apn.is_empty() {
            false => Some(&self.effective_apn),
            true => (!saved.is_empty()).then_some(saved),
        }
    }

    /// Whether the provider's own words say something the pages cannot: why
    /// it stopped, or what it is waiting to try again.
    pub fn complains(&self) -> bool {
        matches!(self.state.as_str(), "error" | "waiting") && !self.message.is_empty()
    }
}

impl App {
    /// How mobile data stands, as the provider's status file last told it:
    /// none where it tells of nothing this build can trust.
    pub fn set_cellular(&mut self, c: Option<Cellular>) {
        if self.state.cellular == c {
            return;
        }
        self.state.cellular = c;
        if matches!(self.screen(), Screen::Cellular | Screen::CellularPin) {
            self.refresh();
        }
        // The status bar shows it over every page.
        self.dirty = true;
    }

    /// The switch was turned: the provider is asked, and nothing here is
    /// assumed of the answer, since it is the one that holds the modem. How it
    /// was turned is kept as where the user left the switch, so that a start
    /// where mobile data was on asks for a call again.
    pub fn cellular_asked(&mut self, on: bool) -> Effect {
        self.state.cellular_on = on;
        self.state.cellular_reply = None;
        self.refresh();
        Effect::Cellular(on)
    }

    /// The APN typed was applied: it is the name a call is asked on from now
    /// on, and it is kept whatever comes of asking, since it is the user's
    /// choice and not the provider's answer. The page it was typed on is left
    /// for the one that shows it.
    ///
    /// The provider is asked for a call on it only where a call is already
    /// asked for or up: with mobile data off, a name applied takes effect at
    /// the next call rather than opening one behind the switch the user left
    /// off, which is what the stock settings do and what a page that turned
    /// mobile data on by itself would be lying about. Where nothing is asked,
    /// the page says so, since a name that changed nothing on screen would look
    /// as though it had not been kept.
    pub fn apn_asked(&mut self, apn: String, now: u64) -> Vec<Effect> {
        // A call is dialled where the switch was left on, and where the
        // provider reports one standing or being asked for: the switch says
        // what is wanted, the provider what is there, and either is reason
        // enough to ask for a call on the name just given.
        let dialling = self.state.cellular_on || self.state.cellular.as_ref().is_some_and(|c| c.enabled || c.connected);
        self.state.apn_set = apn.clone();
        self.state.cellular_reply = None;
        self.refresh();
        if dialling {
            return vec![Effect::SetApn(apn)];
        }
        let l = self.state.lang;
        self.say(l.pick(texts::cellular::APN_KEPT_OFF), now);
        Vec::new()
    }

    /// What the provider answered a command with: nothing where it went, and
    /// its own words where it would not, which the page shows as it wrote
    /// them.
    pub fn cellular_told(&mut self, reply: Result<(), String>) {
        self.state.cellular_reply = reply.err();
        if matches!(self.screen(), Screen::Cellular | Screen::CellularPin) {
            self.refresh();
        }
    }

    /// How mobile data's bytes went between the last two readings of the
    /// counters of its interface, which only the status bar shows.
    pub fn set_cellular_flow(&mut self, flow: Flow) {
        if self.state.cellular_flow != flow {
            self.state.cellular_flow = flow;
            self.dirty = true;
        }
    }

    /// What the status bar shows of mobile data: the signal's arcs wherever
    /// the provider measured them, the dot of a data call that is up, the
    /// arrows of the bytes going each way, and how fast they went in all.
    ///
    /// The arcs show whether a call is up or not, since a radio that is up
    /// with no data call has a signal like any other, and the provider
    /// measures it either way. They are none where `bars` is none, which is
    /// what it says where its measurement did not hold: an empty fan would
    /// read as a signal measured at nothing, which is a different thing and a
    /// lie. Nothing shows at all where there is neither a measurement nor a
    /// call, and that is most of what a status can say: a status file gone or
    /// one left by a provider that is no longer there are the same, and a SIM
    /// PIN's page carries the prompt while the bar keeps quiet.
    ///
    /// The figure is the throughput the call's interface counters gave over
    /// the last second, which is the quantity the WLAN's mark shows from its
    /// own counters: neither is a link rate, so the two numbers mean the same
    /// thing and are read the same way.
    pub fn cell_mark(&self) -> Option<CellMark> {
        let c = self.state.cellular.as_ref()?;
        // The bar draws the signal as four bars, so it counts them as the
        // provider did: the fan the pages draw has three arcs and steps the
        // same measurement down to them, and that step belongs to the fan, not
        // to this mark.
        let level = c.bars.map(|bars| bars as u8);
        if level.is_none() && !c.connected {
            return None;
        }
        let flow = self.state.cellular_flow;
        let (speed, unit) = fmt::speed(flow.rx + flow.tx);
        Some(CellMark { level, data: c.connected, receiving: flow.receiving, sending: flow.sending, speed, unit })
    }
}

/// What turns down a PIN the modem cannot take, as the provider does: four to
/// eight digits and nothing else.
pub(super) fn valid_pin(pin: &str) -> bool {
    (4..=8).contains(&pin.len()) && pin.chars().all(|ch| ch.is_ascii_digit())
}

/// The provider's status as its file holds it, a flat object of texts,
/// numbers and switches, which is read here without a JSON library: the
/// recovery carries none, and everything the pages show is a member of that
/// object. `None` where the text is not that object at all.
pub fn cellular_status(text: &str) -> Option<Cellular> {
    let members = members(text);
    let at = |key: &str| members.iter().find(|(name, _)| name == key).map(|(_, value)| value.as_str());
    let flag = |key: &str| at(key) == Some("true");
    let number = |key: &str| at(key).and_then(|value| value.parse::<i64>().ok());
    let whole = |key: &str| number(key).and_then(|n| u32::try_from(n).ok());
    // A status that names no phase is not one the pages can show anything of.
    let state = at("state")?;
    let address = at("address").unwrap_or_default();
    let connected = flag("connected");
    let mut dns: Vec<String> = ["dns1", "dns2"]
        .iter()
        .filter_map(|key| at(key))
        .filter(|server| !server.is_empty() && *server != "0.0.0.0")
        .map(str::to_string)
        .collect();
    dns.dedup();
    Some(Cellular {
        available: flag("available"),
        enabled: flag("enabled"),
        connected,
        state: state.to_string(),
        message: at("message").unwrap_or_default().to_string(),
        modem: None,
        bars: number("bars").filter(|bars| (0..=4).contains(bars)).and_then(|bars| i32::try_from(bars).ok()),
        dbm: number("signal_dbm").filter(|_| flag("signal_valid")).and_then(|dbm| i32::try_from(dbm).ok()),
        plmn: at("plmn").filter(|plmn| (5..=6).contains(&plmn.len()) && plmn.chars().all(|ch| ch.is_ascii_digit())).map(str::to_string),
        spn: at("spn").unwrap_or_default().to_string(),
        technology: at("technology").unwrap_or_default().to_string(),
        sim_state: at("sim_state").unwrap_or_default().to_string(),
        pin_retries: whole("pin_retries"),
        pin_request: at("pin_request").unwrap_or_default().to_string(),
        sim_id: at("sim_id").unwrap_or_default().to_string(),
        apn: at("apn").unwrap_or_default().to_string(),
        effective_apn: at("effective_apn").unwrap_or_default().to_string(),
        apn_source: at("apn_source").unwrap_or_default().to_string(),
        subscription: whole("active_subscription").and_then(|sim| u8::try_from(sim).ok()).unwrap_or(1),
        link: (connected && !address.is_empty()).then(|| Link {
            address: address.to_string(),
            gateway: at("gateway").unwrap_or_default().to_string(),
            dns,
            mtu: whole("mtu"),
            interface: at("interface").unwrap_or_default().to_string(),
            apn: at("effective_apn").filter(|apn| !apn.is_empty()).or_else(|| at("apn")).unwrap_or_default().to_string(),
        }),
        boot_id: at("boot_id").unwrap_or_default().to_string(),
        pid: whole("pid").unwrap_or(0),
    })
}

/// The members of the flat object `text` writes, each name with its value as
/// text: a text without its quotes and with its escapes read, a number or a
/// switch as it stands. A member that is an object or an array is passed
/// over, name and all: the provider writes the SIM list and the PIN's answer
/// that way, and the pages show none of what they hold.
fn members(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut at = skip(text, 0);
    if !text[at..].starts_with('{') {
        return out;
    }
    at += 1;
    loop {
        at = skip(text, at);
        if !text[at..].starts_with('"') {
            return out;
        }
        let Some((name, past)) = quoted(text, at) else { return out };
        at = skip(text, past);
        if !text[at..].starts_with(':') {
            return out;
        }
        at = skip(text, at + 1);
        if text[at..].starts_with('"') {
            let Some((value, past)) = quoted(text, at) else { return out };
            out.push((name, value));
            at = past;
        } else if text[at..].starts_with(['{', '[']) {
            at = nested(text, at);
        } else {
            let end = text[at..].find([',', '}']).map_or(text.len(), |k| at + k);
            out.push((name, text[at..end].trim().to_string()));
            at = end;
        }
        // Each member after the first follows a comma; the object ends where
        // one does not.
        at = skip(text, at);
        if !text[at..].starts_with(',') {
            return out;
        }
        at += 1;
    }
}

/// Past the spaces at `at`.
fn skip(text: &str, mut at: usize) -> usize {
    while let Some(ch) = text[at..].chars().next().filter(|ch| ch.is_whitespace()) {
        at += ch.len_utf8();
    }
    at
}

/// The text whose opening quote stands at `at`, and where it ends: its
/// escapes read, as the provider writes a text that holds none of them
/// itself.
fn quoted(text: &str, at: usize) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut chars = text[at + 1..].char_indices();
    while let Some((k, ch)) = chars.next() {
        match ch {
            '"' => return Some((out, at + k + 2)),
            '\\' => match chars.next()?.1 {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                'u' => {
                    let hex: String = (0..4).filter_map(|_| chars.next()).map(|(_, digit)| digit).collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
                other => out.push(other),
            },
            other => out.push(other),
        }
    }
    None
}

/// Where the object or array opening at `at` closes.
fn nested(text: &str, at: usize) -> usize {
    let mut depth = 0usize;
    let mut i = at;
    while let Some(ch) = text[i..].chars().next() {
        match ch {
            '"' => match quoted(text, i) {
                Some((_, past)) => {
                    i = past;
                    continue;
                }
                None => return text.len(),
            },
            '{' | '[' => depth += 1,
            '}' | ']' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += ch.len_utf8();
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::*;

    /// A status file as the provider writes one, with what it holds of the
    /// data call filled in.
    const CONNECTED: &str = r#"{"active_subscription":1,"address":"10.31.7.42","bars":3,"boot_id":"1f2e","connected":true,"dns1":"10.31.0.1","dns2":"10.31.0.1","effective_apn":"ctnet","enabled":true,"gateway":"10.31.7.1","interface":"rmnet_aera","message":"Mobile data connected","mtu":1500,"nr_sample_count":7,"nr_summary":"LTE","pin_request":"812-3","pin_retries":3,"pid":812,"registered":true,"signal_dbm":-97,"signal_valid":true,"sim_id":"8944","sim_state":"ready","sims":[{"id":"8944","retries":3,"slot":1,"state":"ready"}],"spn":"CT","state":"connected","technology":"4G","version":1}"#;

    fn status(state: &str) -> Cellular {
        Cellular {
            available: true,
            enabled: true,
            connected: false,
            state: state.into(),
            boot_id: "1f2e".into(),
            pid: 812,
            ..Cellular::default()
        }
    }

    #[test]
    fn the_status_file_is_read_for_what_the_page_shows_and_nothing_else() {
        let c = cellular_status(CONNECTED).expect("a status the provider writes");
        assert_eq!((c.state.as_str(), c.enabled, c.connected), ("connected", true, true));
        assert_eq!((c.bars, c.dbm), (Some(3), Some(-97)));
        assert_eq!((c.technology.as_str(), c.sim_state.as_str()), ("4G", "ready"));
        assert_eq!((c.pin_retries, c.sim_id.as_str()), (Some(3), "8944"));
        assert_eq!(c.spn.as_str(), "CT", "the name the SIM gives of the network it is of");
        let link = c.link.as_ref().expect("the call is up");
        assert_eq!((link.address.as_str(), link.mtu), ("10.31.7.42", Some(1500)));
        assert_eq!(link.dns, ["10.31.0.1"], "the second server is the first's, and shows once");
        assert_eq!((link.interface.as_str(), link.apn.as_str()), ("rmnet_aera", "ctnet"));
        assert_eq!((c.boot_id.as_str(), c.pid), ("1f2e", 812));
        assert!(c.running("1f2e", true));
        assert!(!c.running("1f2e", false), "the provider it was written by has gone");
        assert!(!c.running("a3c9", true), "or it is of a start that is over");
        // The list of SIMs and the answer to a PIN are objects and arrays,
        // which the pages show nothing of: what stands beside them is read,
        // and they are passed over.
        assert_eq!(members(r#"{"a":{"b":1},"c":[1,{"d":"e"}],"f":"g"}"#), [("f".to_string(), "g".to_string())]);
        // A text with escapes in it reads as it was written, and a file
        // that is no status at all reads as none.
        assert_eq!(members(r#"{"a":"q\"\\\n\u00e9"}"#), [("a".to_string(), "q\"\\\né".to_string())]);
        assert!(cellular_status("").is_none());
        assert!(cellular_status(r#"{"connected":true}"#).is_none(), "a status that names no phase says nothing");
    }

    #[test]
    fn the_carrier_is_the_network_this_build_names_else_the_sim_s_own() {
        // The name this build knows for the serving network's PLMN comes
        // first, in the language the pages are read in.
        let mut cell = Cellular { plmn: Some("46011".into()), spn: "CT".into(), ..Cellular::default() };
        assert_eq!(cell.carrier(Lang::Hans), Some("中国电信"));
        assert_eq!(cell.carrier(Lang::En), Some("China Telecom"));
        // A PLMN this build knows no name for leaves it to the SIM's own name,
        // which is a name the pages show as it stands rather than digits.
        cell.plmn = Some("46099".into());
        assert_eq!(cell.carrier(Lang::Hans), Some("CT"));
        // With neither, the digits are what the network says.
        cell.spn.clear();
        assert_eq!(cell.carrier(Lang::Hans), Some("46099"));
        // A provider that read no PLMN leaves the SIM's own name alone, and
        // both gone leaves the row unsaid.
        cell.spn = "CT".into();
        cell.plmn = None;
        assert_eq!(cell.carrier(Lang::Hans), Some("CT"));
        cell.spn.clear();
        assert_eq!(cell.carrier(Lang::Hans), None);
        // The status file carries both, which is what the row is read from.
        let status = cellular_status(CONNECTED).expect("a status the provider writes");
        assert_eq!(status.carrier(Lang::En), Some("CT"), "the SIM's name, since the status names no PLMN");
    }

    #[test]
    fn the_status_bar_shows_mobile_data_only_where_it_can_know_it() {
        let mut app = App::new(Screen::Home, W, H, PPD);
        // No status file yet, or one left by a provider that has gone: the
        // pages are told none, and the bar says nothing.
        assert!(app.cell_mark().is_none());
        // Switched off with the modem never brought up.
        app.set_cellular(Some(Cellular { enabled: false, ..status("off") }));
        assert!(app.cell_mark().is_none());
        // The modem up with no data call is the same from here: the
        // provider measures no signal until data is connected, and an empty
        // fan would say "no signal", which is not what that means.
        app.set_cellular(Some(Cellular { enabled: false, connected: false, modem: Some("ONLINE".into()), ..status("off") }));
        assert!(app.cell_mark().is_none());
        // A SIM PIN holds the call up, and the page carries the prompt.
        app.set_cellular(Some(status("pin_required")));
        assert!(app.cell_mark().is_none());
        // Connected: the arcs the provider measured, and the dot.
        let up = Cellular { connected: true, bars: Some(3), dbm: Some(-97), ..status("connected") };
        app.set_cellular(Some(up));
        let mark = app.cell_mark().expect("the bar shows a call that is up");
        assert_eq!((mark.level, mark.data), (Some(3), true));
        // A measurement that did not hold leaves the dot alone: the call is
        // up, and what its signal is is not known.
        let unmeasured = Cellular { connected: true, bars: None, dbm: None, ..status("connected") };
        app.set_cellular(Some(unmeasured));
        let mark = app.cell_mark().expect("the bar still shows a call that is up");
        assert_eq!((mark.level, mark.data), (None, true));
        assert_eq!(fmt::cell_signal_level(0), 0, "a signal the provider measured at nothing lights no arc");
        assert_eq!(fmt::cell_signal_level(4), 3, "and its four bars light the fan whole");
    }

    #[test]
    fn the_switch_asks_the_provider_and_its_refusal_shows_in_its_own_words() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Cellular, W, H, PPD);
        app.set_cellular(Some(Cellular { enabled: false, ..status("off") }));
        assert_eq!(tap(&mut app, &f, &i, Action::Toggle(Switch::Cellular)), vec![Effect::Cellular(true)], "the switch asks for the call");
        // The provider turns the request down, and the page shows what it
        // said rather than a switch that looks as though it worked.
        let refusal = "Mobile data is already active or starting. Disconnect before changing APN or SIM";
        app.cellular_told(Err(refusal.into()));
        app.frame(&f, &i);
        assert_eq!(app.state.cellular_reply.as_deref(), Some(refusal));
        assert!(!app.state.cellular.as_ref().unwrap().enabled, "the switch shows what the provider says, not what was asked");
        assert_eq!(tap(&mut app, &f, &i, Action::Toggle(Switch::Cellular)), vec![Effect::Cellular(true)]);
        assert!(app.state.cellular_reply.is_none(), "asking again puts the last answer behind");
    }

    #[test]
    fn an_apn_is_typed_on_its_own_page_and_applying_it_asks_for_that_one() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Cellular, W, H, PPD);
        // The call up on an APN the modem's own settings gave, with none
        // asked for.
        let up = Cellular { connected: true, effective_apn: "ctnet".into(), apn_source: "default settings".into(), ..status("connected") };
        app.set_cellular(Some(up.clone()));
        tap(&mut app, &f, &i, Action::OpenApn);
        assert_eq!(app.screen(), Screen::CellularApn, "the APN is typed on a page of its own");
        assert_eq!(app.state.apn.as_str(), "", "the field starts from what was asked for, and nothing was");
        for ch in "example".chars() {
            tap(&mut app, &f, &i, Action::Type(Cap::Char(ch)));
        }
        assert_eq!(app.state.apn.as_str(), "example", "what is typed is held on the app, so it outlives a repaint");
        app.frame(&f, &i);
        assert_eq!(app.state.apn.as_str(), "example");
        let fx = tap(&mut app, &f, &i, Action::Type(Cap::Enter));
        assert!(fx.contains(&Effect::SetApn("example".into())), "applying asks the provider for the call on it");
        assert_eq!(app.screen(), Screen::Cellular, "and the page that shows the call is the one it returns to");
        // Emptied, the field asks for none at all: the ordinary case, where
        // the modem's own settings give it.
        tap(&mut app, &f, &i, Action::OpenApn);
        assert_eq!(app.state.apn.as_str(), "example", "the page opens on the name applied, which is the one a call is asked on");
        for _ in 0.."example".len() {
            tap(&mut app, &f, &i, Action::Type(Cap::Backspace));
        }
        let fx = tap(&mut app, &f, &i, Action::Type(Cap::Enter));
        assert!(fx.contains(&Effect::SetApn(String::new())), "and an empty name asks for none, which is what the modem's own settings answer");
        assert_eq!(app.state.apn_set.as_str(), "", "the empty name is what is kept, as any other name is");
    }

    #[test]
    fn the_apn_shows_what_was_resolved_and_where_it_came_from() {
        let mut cell = Cellular { apn: String::new(), effective_apn: "ctnet".into(), apn_source: "default settings".into(), ..Cellular::default() };
        assert_eq!(cell.apn_from("", Lang::Hans), Some("由调制解调器的默认设置提供"), "the modem supplied it");
        cell.apn_source = "profile".into();
        assert_eq!(cell.apn_from("", Lang::Hans), Some("来自 SIM 卡自带的配置"), "or the SIM's own profile gave it");
        // A name given is the one that is dialled, whatever the source says.
        cell.apn = "example".into();
        assert_eq!(cell.apn_from("", Lang::Hans), Some("由你指定"), "and a name given is named as the user's");
        // Nothing resolved yet is nothing to say of where it came from.
        let nothing = Cellular::default();
        assert_eq!(nothing.apn_from("", Lang::Hans), None);
    }

    #[test]
    fn a_name_the_user_applied_is_the_one_the_page_names_with_no_call_up() {
        // The provider clears what it resolved as a call is torn down, so with
        // mobile data off the status names neither an APN nor where one came
        // from, and yet the next call will be dialled on the name last applied.
        let off = Cellular { available: true, state: "off".into(), ..Cellular::default() };
        assert_eq!(off.apn_shown(""), None, "nothing known at all is nothing to show");
        assert_eq!(off.apn_shown("example"), Some("example"), "the name last applied is what the next call is dialled on");
        assert_eq!(off.apn_from("example", Lang::Hans), Some("由你指定"), "and it is the user's name, whatever the provider last resolved");
        assert_eq!(off.apn_from("", Lang::Hans), None, "with no name applied and nothing resolved, there is nothing to say of it");
        // A call that is up names what it runs on, which outranks the name
        // applied: the provider resolved that one, and it is the truth of the
        // call as it stands.
        let up = Cellular { connected: true, effective_apn: "ctnet".into(), apn_source: "profile".into(), ..off.clone() };
        assert_eq!(up.apn_shown("example"), Some("ctnet"));
        assert_eq!(up.apn_from("example", Lang::Hans), Some("由你指定"), "a name applied is still the user's, even where the call resolved another");
        // With no name applied, where the resolved one came from is what shows.
        assert_eq!(up.apn_from("", Lang::Hans), Some("来自 SIM 卡自带的配置"));
    }

    #[test]
    fn an_apn_applied_with_mobile_data_off_is_kept_and_dials_nothing() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Cellular, W, H, PPD);
        // Switched off: the provider holds no call and is not waiting on one.
        app.set_cellular(Some(Cellular { enabled: false, connected: false, ..status("off") }));
        assert!(!app.state.cellular_on, "a recovery starts with mobile data off");
        tap(&mut app, &f, &i, Action::OpenApn);
        for ch in "example".chars() {
            tap(&mut app, &f, &i, Action::Type(Cap::Char(ch)));
        }
        let fx = tap(&mut app, &f, &i, Action::Type(Cap::Enter));
        assert!(!fx.iter().any(|fx| matches!(fx, Effect::SetApn(_))), "nothing is dialled behind a switch the user left off: {fx:?}");
        assert_eq!(app.state.apn_set.as_str(), "example", "and the name is kept, which is what the next call is dialled on");
        assert_eq!(app.screen(), Screen::Cellular, "the page that shows the call is the one it returns to");
        app.frame(&f, &i);
        assert_eq!(toast(&app), Some("已保存。移动数据是关闭的，开启后会用它拨号。"), "the page says the name was kept rather than leaving it looking lost");
        // With the switch on, the same name is dialled, since a change of name
        // on a call asked for is one the provider can take.
        app.state.cellular_on = true;
        tap(&mut app, &f, &i, Action::OpenApn);
        assert_eq!(app.state.apn.as_str(), "example", "the page opens on the name kept, so it is not lost by opening it");
        for _ in 0.."example".len() {
            tap(&mut app, &f, &i, Action::Type(Cap::Backspace));
        }
        for ch in "example.org".chars() {
            tap(&mut app, &f, &i, Action::Type(Cap::Char(ch)));
        }
        let fx = tap(&mut app, &f, &i, Action::Type(Cap::Enter));
        assert!(fx.contains(&Effect::SetApn("example.org".into())), "with mobile data on, applying one dials it: {fx:?}");
        assert_eq!(app.state.apn_set.as_str(), "example.org");
    }

    #[test]
    fn a_sim_pin_is_typed_on_the_keyboard_and_sent_with_the_request_it_answers() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Cellular, W, H, PPD);
        let mut waiting = status("pin_required");
        waiting.pin_retries = Some(2);
        waiting.pin_request = "812-3".into();
        waiting.sim_id = "8944".into();
        app.set_cellular(Some(waiting));
        tap(&mut app, &f, &i, Action::OpenPin);
        assert_eq!(app.screen(), Screen::CellularPin, "the PIN is typed on a page of its own");
        assert!(tap(&mut app, &f, &i, Action::Type(Cap::Enter)).is_empty());
        assert_eq!(toast(&app), Some("请输入 4 到 8 位 SIM 卡 PIN"), "a PIN the modem cannot take is turned down here");
        for ch in "123456789".chars() {
            tap(&mut app, &f, &i, Action::Type(Cap::Char(ch)));
        }
        assert!(tap(&mut app, &f, &i, Action::Type(Cap::Enter)).is_empty());
        assert_eq!(toast(&app), Some("请输入 4 到 8 位 SIM 卡 PIN"), "a PIN nine digits long is turned down");
        assert_eq!(app.state.pin.as_str(), "", "a PIN the modem turns down is not kept");
        for ch in "12345678".chars() {
            tap(&mut app, &f, &i, Action::Type(Cap::Char(ch)));
        }
        let fx = tap(&mut app, &f, &i, Action::Type(Cap::Enter));
        assert!(!format!("{fx:?}").contains("12345678"), "what is printed leaves the PIN out");
        assert_eq!(fx, vec![Effect::VerifyPin { pin: Secret("12345678".into()), request: "812-3".into(), id: "8944".into() }]);
        assert_eq!(app.state.pin.as_str(), "", "the PIN is not held on to");
        assert_eq!(app.screen(), Screen::Cellular);
    }
}
