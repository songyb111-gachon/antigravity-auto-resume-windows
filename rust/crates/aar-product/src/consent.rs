//! Only a validated refusal of consent returns the claim without a launch
//! retry (transport.py:160). The generic adapter calls every refusal app_refused.
use car_appjoin::{AppBackend, Backend, Join, LaunchGuard, UsageImage};
use car_machine::{
    json::{Str, Value},
    pyval::Py,
};
use std::rc::Rc;

pub struct DesktopBackend(pub Rc<Join>);

impl DesktopBackend {
    fn app(&self) -> AppBackend {
        AppBackend(self.0.clone())
    }
}

impl Backend for DesktopBackend {
    fn send(&self, thread: &str, prompt: &Str, guard: &dyn LaunchGuard) -> Py<Value> {
        let mut result = self.app().send(thread, prompt, guard)?;
        if let Value::Object(row) = &mut result
            && row.get("outcome") == Some(&Value::from("not_started"))
            && row.get("error_code") == Some(&Value::from("app_refused"))
            && row.get("reason") == Some(&Value::from("consent"))
        {
            row.insert("error_code".into(), Value::from("queue_consent_refused"));
        }
        Ok(result)
    }

    fn app_identity(&self) -> Py<Value> {
        self.app().app_identity()
    }
    fn app_for_thread(&self, thread: &str) -> Py<Value> {
        self.app().app_for_thread(thread)
    }
    fn loaded(&self, thread: &str, identity: &Value) -> Py<Value> {
        self.app().loaded(thread, identity)
    }
    fn usage_about(&self, thread: &str) {
        self.app().usage_about(thread)
    }
    fn usage_image(&self) -> Option<UsageImage> {
        self.app().usage_image()
    }
    fn as_argument(&self) -> bool {
        self.app().as_argument()
    }
    fn usage(&self) -> Py<Value> {
        self.app().usage()
    }
    fn pending_poll(&self, limits: &Value) -> Option<f64> {
        self.app().pending_poll(limits)
    }
    fn queue_ready(&self) -> bool {
        self.app().queue_ready()
    }
    fn delete_queue(&self, thread: &str, queue: &str) -> Py<Value> {
        self.app().delete_queue(thread, queue)
    }
}
