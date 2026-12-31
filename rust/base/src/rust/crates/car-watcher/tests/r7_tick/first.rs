use super::r7_tick::{Engine, isolated};
use car_machine::json::{Map, Value};
use car_policy::{plug::Guarded, settings::managed::Managed};
use car_store::session::Store;
use car_watcher::{
    app::{App, EngineMaker},
    fail::Res,
    watchloop::{self, Loop, TickEngine},
};
use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc};

struct Discovery {
    save: Rc<RefCell<Option<PathBuf>>>,
    calls: Rc<RefCell<Vec<Value>>>,
}

impl EngineMaker for Discovery {
    fn engine(
        &mut self,
        store: &Rc<Store>,
        _: &Map,
        _: &Managed,
        _: Arc<Guarded>,
    ) -> Res<Box<dyn TickEngine>> {
        if let Some(path) = self.save.borrow_mut().take() {
            std::fs::write(
                path,
                r#"{"quiet_hours_start":"00:00","quiet_hours_end":"23:59"}"#,
            )
            .unwrap();
        }
        Ok(Box::new(Engine {
            store: store.clone(),
            failure: None,
            policy: Some(self.calls.clone()),
        }))
    }
}

pub(super) fn check(test: &str, edit: bool) {
    let save = Rc::default();
    let calls = Rc::default();
    let maker = Discovery {
        save: Rc::clone(&save),
        calls: Rc::clone(&calls),
    };
    let Some(start) = isolated::start(test, Box::new(maker)) else {
        return;
    };
    if edit {
        *save.borrow_mut() = Some(start.paths.path(car_config::Which::SettingsFile).to_owned());
    }
    assert_eq!(
        watchloop::run(&mut App::new(start), &mut Loop::new(), false, None),
        0
    );
    let expected = if edit {
        vec![Value::from("00:00"), "tick".into()]
    } else {
        vec!["tick".into()]
    };
    assert_eq!(*calls.borrow(), expected);
}
