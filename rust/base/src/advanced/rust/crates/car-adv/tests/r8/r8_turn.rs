use super::*;
use crate::runtime::outside_the_gil;
use car_machine::caught::catch;
use car_policy::plug::{Answer, Errand, Guards, HookFailed};
use std::sync::{Barrier, mpsc::channel};

struct Bound(Option<Binding>);
impl Code for Bound {
    fn bind(&mut self, binding: Binding) -> Option<Result<(), Raised>> {
        self.0 = Some(binding);
        Some(Ok(()))
    }
    fn tick(&mut self, _: &dyn View) -> Spoke {
        let binding = self.0.as_ref().unwrap();
        Ok(Said::Value(
            binding.with(|_| Value::from(binding.capability())).unwrap(),
        ))
    }
}

#[test]
fn a_hook_asks_its_binding_inside_the_turn() {
    let home = Home::new("binding");
    let plug = home.plug(Arc::new(|_, _| Some(Box::new(Bound(None)))));
    plug.runtime().enter(|r| {
        let answer = r
            .call(r.registry.get(ID).unwrap(), |c| c.tick(&NoView))
            .unwrap();
        assert_eq!(answer.as_value(), Some(&Value::from(ID)));
    });
}

#[test]
fn a_panic_in_a_turn_or_wait_gives_back_every_entry() {
    let home = Home::new("unwind");
    let plug = home.plain();
    for wait in [true, false] {
        let shared = plug.runtime().clone();
        assert!(
            catch(|| shared.enter(|_| shared.enter(|_| {
                if wait {
                    outside_the_gil(|| panic!("wait"))
                }
                panic!("hook")
            })))
            .is_err()
        );
        let (send, receive) = channel();
        let other = std::thread::spawn(move || shared.enter(|_| send.send(()).unwrap()));
        receive.recv_timeout(Duration::from_secs(1)).unwrap();
        other.join().unwrap();
    }
}

#[test]
fn the_last_owner_on_a_panicking_worker_closes_the_file() {
    let home = Home::new("drop");
    let plug = home.plain();
    let shared = plug.runtime().clone();
    let path = shared.enter(|r| {
        r.state.writing(|_| Ok(())).unwrap();
        r.state.path.clone()
    });
    let weak = Arc::downgrade(&shared);
    drop(plug);
    std::thread::spawn(move || {
        let last = weak.upgrade().unwrap();
        drop(shared);
        assert!(catch(move || last.enter(|_| panic!("last turn"))).is_err());
        assert!(weak.upgrade().is_none());
    })
    .join()
    .unwrap();
    std::fs::remove_file(path).expect("closed at the last drop");
}

struct Job;
impl Errand for Job {
    fn run(&self, _: &dyn View, _: &mut Guards<'_>) -> Result<Value, HookFailed> {
        Ok(Value::Null)
    }
}

type Order = Arc<Mutex<Vec<std::thread::ThreadId>>>;
struct Alternate(Order, bool);
impl Code for Alternate {
    fn tend(&mut self, _: &dyn View) -> Option<Spoke> {
        self.0.lock().unwrap().push(std::thread::current().id());
        self.1 = !self.1;
        Some(Ok(if self.1 {
            Said::Errand(Box::new(Job))
        } else {
            Said::Defer
        }))
    }
}
fn alternating(home: &Home, order: Order) -> AdvancedPlug {
    home.plug(Arc::new(move |d, _| {
        if d.id == ID {
            Some(Box::new(Alternate(order.clone(), false)))
        } else {
            Some(Box::new(Empty))
        }
    }))
}
fn answer(plug: &AdvancedPlug) -> bool {
    matches!(plug.tick(&NoView).unwrap(), Answer::Is(_))
}

#[test]
fn concurrent_ticks_match_a_serial_replay_in_admission_order() {
    const N: usize = 4;
    const M: usize = 16;
    let home = Home::new("concurrent");
    let order = Order::default();
    let plug = alternating(&home, order.clone());
    let start = Barrier::new(N);
    let mut seen = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..N)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    let answers = (0..M)
                        .map(|_| answer(&plug))
                        .collect::<std::collections::VecDeque<_>>();
                    (std::thread::current().id(), answers)
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect::<std::collections::HashMap<_, _>>()
    });
    let replay = Home::new("replay");
    let serial = alternating(&replay, Order::default());
    let admitted = order.lock().unwrap();
    assert_eq!(admitted.len(), N * M);
    for id in admitted.iter() {
        assert_eq!(seen.get_mut(id).unwrap().pop_front(), Some(answer(&serial)));
    }
}
