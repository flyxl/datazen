//! Injected desktop adapter: no real D-Bus, paths or file-manager activation.
use std::{cell::RefCell, rc::Rc};
use datazen_ui::{AppState, Section};
use datazen_ui_api::{ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
    native_ai_profiles::ContextOpenStatus as Status};
use rune::{Env, Runtime};

#[derive(Default)]
struct Probe { begun: Vec<u64>, retired: Vec<u64>, reply: Option<Status> }
struct Host(bool, Rc<RefCell<Probe>>);
impl DesktopAdapter for Host {
    fn supports_native_ai_profiles(&self) -> bool { true }
    fn supports_ai_context_open(&self) -> bool { self.0 }
    fn begin_ai_context_open(&mut self, id: u64) -> Status {
        self.1.borrow_mut().begun.push(id); Status::Pending
    }
    fn poll_ai_context_open(&mut self, id: u64) -> Status {
        assert_eq!(self.1.borrow().begun.last(), Some(&id));
        self.1.borrow_mut().reply.take().unwrap_or(Status::Pending)
    }
    fn retire_ai_context_open(&mut self, id: u64) { self.1.borrow_mut().retired.push(id); }
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>,String> { Ok(Vec::new()) }
    fn read_table_page(&mut self,_:&str,_:u32,_:u32,_:Option<&ColumnSort>,_:Option<&ColumnFilter>)->Result<TablePage,String>{Err("unused".into())}
    fn commit_cells(&mut self,_:&str,_:&[(u32,String,String)])->Result<u32,String>{Err("unused".into())}
}
fn mount(on:bool)->(Runtime<AppState>,Rc<RefCell<Probe>>){
    let probe = Rc::new(RefCell::new(Probe::default()));
    let mut state=datazen_ui::start_shared_app_state(Some(Box::new(Host(on,probe.clone()))));
    state.active=Section::Settings;
    state.set_settings_section("ai");
    let mut rt=Runtime::new(state,datazen_ui::view,(1440.,900.),Env{system_dark:false,scale:1.});
    rt.poll=Some(datazen_ui::app_poll);
    rt.frame(0.);
    rt.frame(0.05);
    (rt,probe)
}
const OPEN:&str="settings-native-ai-open-context";
fn click(rt:&mut Runtime<AppState>){
    let (x,y)=rt.find(OPEN).unwrap(); rt.pointer_down(x,y); rt.frame(0.02);
    rt.pointer_up(x,y); rt.frame(0.02);
}
#[test]
fn capability_and_mount_do_not_send_open() {
    let (rt,probe)=mount(false);assert!(rt.find(OPEN).is_none());assert!(probe.borrow().begun.is_empty());
    let (mut rt,probe)=mount(true);assert!(probe.borrow().begun.is_empty());click(&mut rt);click(&mut rt);
    assert_eq!(probe.borrow().begun.len(),1);
    let old=probe.borrow().begun[0];rt.state.set_settings_section("general");rt.frame(0.05);
    assert_eq!(probe.borrow().retired.as_slice(), &[old]);
    rt.state.set_settings_section("ai");rt.frame(0.05);click(&mut rt);
    assert_ne!(probe.borrow().begun[1],old);
}
#[test]
fn desktop_outcomes_complete_and_enable_an_explicit_retry(){
    for receipt in [Status::Accepted,Status::Cancelled,Status::Refused] {
        let (mut rt,p)=mount(true);click(&mut rt);p.borrow_mut().reply=Some(receipt);
        rt.frame(0.1);rt.frame(0.1);
        assert!(rt.find("settings-native-ai-open-context-status").is_some());
        assert_eq!(p.borrow().begun.len(),1);click(&mut rt);assert_eq!(p.borrow().begun.len(),2);
    }
}
