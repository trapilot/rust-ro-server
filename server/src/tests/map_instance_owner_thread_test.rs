use std::sync::Arc;
use std::thread;

use crate::server::model::events::client_notification::Notification;
use crate::server::model::map_instance::MapInstance;
use crate::server::model::tasks_queue::TasksQueue;
use crate::tests::common::map_instance_helper::create_empty_map_instance;
use crate::tests::common::create_mpsc;

fn empty_instance() -> Arc<MapInstance> {
    let (sender, _receiver) = create_mpsc::<Notification>();
    Arc::new(create_empty_map_instance(sender, Arc::new(TasksQueue::new())))
}

#[test]
fn map_instance_state_mut_on_owner_thread_ok() {
    let instance = empty_instance();
    instance.bind_owner_thread();

    let _state = instance.state_mut();

    assert!(instance.is_owner_thread());
}

#[test]
fn map_instance_state_mut_unbound_ok() {
    let instance = empty_instance();
    let foreign = instance.clone();

    let result = thread::spawn(move || {
        let _state = foreign.state_mut();
    })
    .join();

    assert!(result.is_ok());
    assert!(!instance.is_owner_thread());
}
