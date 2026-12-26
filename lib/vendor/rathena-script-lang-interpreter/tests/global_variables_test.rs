
use std::collections::HashMap;

use std::sync::{Arc, Mutex};
use rathena_script_lang_interpreter::lang::compiler;
use rathena_script_lang_interpreter::lang::value::Value;


use rathena_script_lang_interpreter::lang::vm::{DebugFlag, Vm};
use crate::common::{compile_script, Event, GlobalVariableEntry, VmHook};

mod common;

#[test]
fn char_variable_set_get() {
    // Given
    let events = Arc::new(Mutex::new(HashMap::<String, Event>::new()));
    let classes = compile_script(r#"
    a$ = "hello world";
    set c, 2;
    setd "char_variable" + "$", "using setd";
    set getd("char_variable_set_getd" + "$"), "using set + getd";
    b = 1;
    vm_dump_var("a", a$);
    vm_dump_var("b", b);
    vm_dump_var("c", c);
    vm_dump_var("d", char_variable$);
    vm_dump_var("e", char_variable_set_getd$);
    vm_dump_var("f", getd("char_variable" + "$"));
    vm_dump_var("g", existing_variable); // Variable already exist in DB
    "#, compiler::DebugFlag::None.value()).unwrap();
    let events_clone = events.clone();
    let vm = crate::common::setup_vm(DebugFlag::None.value());
    let vm_hook = VmHook::new(Box::new(move |e| { events_clone.lock().unwrap().insert(e.name.clone(), e); }));
    vm_hook.global_variable_store.lock().unwrap().push(GlobalVariableEntry {
        name: "existing_variable".to_string(),
        value: Value::Number(Some(11)),
        scope: "char_permanent".to_string(),
        index: None
    });
    // When
    Vm::bootstrap(vm.clone(), classes, Box::new(&vm_hook));
    Vm::execute_main_script(vm, Box::new(&vm_hook), vec![]).unwrap();
    // Then
    assert_eq!(String::from("hello world"), events.lock().unwrap().get("a").unwrap().value.string_value().unwrap().clone());
    assert_eq!(String::from("hello world"), vm_hook.find_global_by_name_and_scope(&String::from("a$"), &String::from("char_permanent")).unwrap().value.string_value().unwrap().clone());
    assert_eq!(1, events.lock().unwrap().get("b").unwrap().value.number_value().unwrap().clone());
    assert_eq!(2, events.lock().unwrap().get("c").unwrap().value.number_value().unwrap().clone());
    assert_eq!(String::from("using setd"), events.lock().unwrap().get("d").unwrap().value.string_value().unwrap().clone());
    assert_eq!(String::from("using set + getd"), events.lock().unwrap().get("e").unwrap().value.string_value().unwrap().clone());
    assert_eq!(String::from("using setd"), events.lock().unwrap().get("f").unwrap().value.string_value().unwrap().clone());
    assert_eq!(11, events.lock().unwrap().get("g").unwrap().value.number_value().unwrap().clone());
}
#[test]
fn char_variable_plus_equal() {
    // Given
    let events = Arc::new(Mutex::new(HashMap::<String, Event>::new()));
    let classes = compile_script(r#"
    a$ = "hello";
    a$ += " world";
    vm_dump_var("a", a$);
    "#, compiler::DebugFlag::None.value()).unwrap();
    let events_clone = events.clone();
    let vm = crate::common::setup_vm(DebugFlag::None.value());
    // When
    let vm_hook = VmHook::new(Box::new(move |e| { events_clone.lock().unwrap().insert(e.name.clone(), e); }));
    Vm::bootstrap(vm.clone(), classes, Box::new(&vm_hook));
    Vm::execute_main_script(vm, Box::new(&vm_hook), vec![]).unwrap();
    // Then
    vm_hook.global_variable_store.lock().unwrap().iter().for_each(|entry| println!("{:?}", entry));
    assert_eq!(String::from("hello world"), events.lock().unwrap().get("a").unwrap().value.string_value().unwrap().clone());
}
#[test]
fn char_variable_array() {
    // Given
    let events = Arc::new(Mutex::new(HashMap::<String, Event>::new()));
    let classes = compile_script(r#"
    setarray a$[0], "hello", "world";
    set b[0], 1;
    b[1] = 2;
    copyarray c$[2], a$[1], 1;
    vm_dump_var("array_a_size", getarraysize(a$));
    vm_dump_var("array_c_size", getarraysize(c$));
    vm_dump_var("a0", a$[0]);
    vm_dump_var("a1", a$[1]);
    vm_dump_var("c0", c$[2]);
    vm_dump_var("existing_array_3", existing_array[3]);
    "#, compiler::DebugFlag::None.value()).unwrap();
    let events_clone = events.clone();
    let vm = crate::common::setup_vm(DebugFlag::None.value());
    let vm_hook = VmHook::new(Box::new(move |e| { events_clone.lock().unwrap().insert(e.name.clone(), e); }));
    vm_hook.global_variable_store.lock().unwrap().push(GlobalVariableEntry {
        name: "existing_array".to_string(),
        value: Value::Number(Some(11)),
        scope: "char_permanent".to_string(),
        index: Some(3)
    });vm_hook.global_variable_store.lock().unwrap().push(GlobalVariableEntry {
        name: "existing_array".to_string(),
        value: Value::Number(Some(12)),
        scope: "char_permanent".to_string(),
        index: Some(4)
    });
    // When
    Vm::bootstrap(vm.clone(), classes, Box::new(&vm_hook));
    Vm::execute_main_script(vm, Box::new(&vm_hook), vec![]).unwrap();
    // Then
    vm_hook.global_variable_store.lock().unwrap().iter().for_each(|entry| println!("{:?}", entry));
    assert_eq!(2, events.lock().unwrap().get("array_a_size").unwrap().value.number_value().unwrap().clone());
    assert_eq!(3, events.lock().unwrap().get("array_c_size").unwrap().value.number_value().unwrap().clone());
    assert_eq!(String::from("hello"), events.lock().unwrap().get("a0").unwrap().value.string_value().unwrap().clone());
    assert_eq!(String::from("world"), events.lock().unwrap().get("a1").unwrap().value.string_value().unwrap().clone());
    assert_eq!(String::from("world"), events.lock().unwrap().get("c0").unwrap().value.string_value().unwrap().clone());
    assert_eq!(11, events.lock().unwrap().get("existing_array_3").unwrap().value.number_value().unwrap().clone());
}

#[test]
fn deletearray_global_char_variable_array() {
    // Given
    let events = Arc::new(Mutex::new(HashMap::<String, Event>::new()));
    let classes = compile_script(r#"
    setarray a$[0], "hello", "world";
    vm_dump_var("array_size", getarraysize(a$));
    vm_dump_var("a0", a$[0]);
    vm_dump_var("a1", a$[1]);
    deletearray a$[0], getarraysize(a$);
    vm_dump_var("array_size_after_delete", getarraysize(a$));
    vm_dump_var("a0_after_delete", a$[0]);
    vm_dump_var("a1_after_delete", a$[1]);
    "#, compiler::DebugFlag::None.value()).unwrap();
    let events_clone = events.clone();
    let vm = crate::common::setup_vm(DebugFlag::None.value());
    let vm_hook = VmHook::new(Box::new(move |e| { events_clone.lock().unwrap().insert(e.name.clone(), e); }));
    // When
    Vm::bootstrap(vm.clone(), classes, Box::new(&vm_hook));
    Vm::execute_main_script(vm, Box::new(&vm_hook), vec![]).unwrap();
    // Then
    vm_hook.global_variable_store.lock().unwrap().iter().for_each(|entry| println!("{:?}", entry));
    assert_eq!(2, events.lock().unwrap().get("array_size").unwrap().value.number_value().unwrap().clone());
    assert_eq!(String::from("hello"), events.lock().unwrap().get("a0").unwrap().value.string_value().unwrap().clone());
    assert_eq!(String::from("world"), events.lock().unwrap().get("a1").unwrap().value.string_value().unwrap().clone());
    assert_eq!(0, events.lock().unwrap().get("array_size_after_delete").unwrap().value.number_value().unwrap().clone());
    assert_eq!(true, events.lock().unwrap().get("a0_after_delete").unwrap().value.is_empty());
    assert_eq!(true, events.lock().unwrap().get("a1_after_delete").unwrap().value.is_empty());
}


#[test]
fn global_array_get_ref() {
    // Given
    let events = Arc::new(Mutex::new(HashMap::<String, Event>::new()));
    let classes = compile_script(r#"
    setarray a$[0], "hello", "world";
    nativeacceptingarrayref getglobalarrayref(a$);
    "#, compiler::DebugFlag::None.value()).unwrap();
    let events_clone = events;
    let vm = crate::common::setup_vm(DebugFlag::None.value());
    let vm_hook = VmHook::new(Box::new(move |e| { events_clone.lock().unwrap().insert(e.name.clone(), e); }));
    // When
    Vm::bootstrap(vm.clone(), classes, Box::new(&vm_hook));
    Vm::execute_main_script(vm, Box::new(&vm_hook), vec![]).unwrap();
}

fn run_with_store(script: &str, seed: Vec<GlobalVariableEntry>) -> (VmHook, Arc<Mutex<HashMap<String, Event>>>) {
    let events = Arc::new(Mutex::new(HashMap::<String, Event>::new()));
    let classes = compile_script(script, compiler::DebugFlag::None.value()).unwrap();
    let events_clone = events.clone();
    let vm = crate::common::setup_vm(DebugFlag::None.value());
    let vm_hook = VmHook::new(Box::new(move |e| { events_clone.lock().unwrap().insert(e.name.clone(), e); }));
    vm_hook.global_variable_store.lock().unwrap().extend(seed);
    Vm::bootstrap(vm.clone(), classes, Box::new(&vm_hook));
    Vm::execute_main_script(vm, Box::new(&vm_hook), vec![]).unwrap();
    (vm_hook, events)
}

#[test]
fn string_array_global_name_has_dollar_suffix() {
    // When
    let (vm_hook, _) = run_with_store(r#"setarray a$[0], "hello", "world";"#, vec![]);
    // Then
    let store = vm_hook.global_variable_store.lock().unwrap();
    let mut indexes: Vec<usize> = store.iter().filter(|e| e.name == "a$").map(|e| e.index.unwrap()).collect();
    indexes.sort();
    assert_eq!(vec![0, 1], indexes);
    assert!(store.iter().all(|e| e.name != "a"));
}

#[test]
fn number_array_global_name_unchanged() {
    // When
    let (vm_hook, _) = run_with_store("setarray b[0], 1, 2;", vec![]);
    // Then
    let store = vm_hook.global_variable_store.lock().unwrap();
    let mut indexes: Vec<usize> = store.iter().filter(|e| e.name == "b").map(|e| e.index.unwrap()).collect();
    indexes.sort();
    assert_eq!(vec![0, 1], indexes);
    assert!(store.iter().all(|e| e.name != "b$"));
}

#[test]
fn seeded_string_array_loads() {
    // Given
    let seed = vec![GlobalVariableEntry {
        name: "existing_str$".to_string(),
        value: Value::String(Some("x".to_string())),
        scope: "char_permanent".to_string(),
        index: Some(1),
    }];
    // When
    let (_, events) = run_with_store(r#"vm_dump_var("s1", existing_str$[1]);"#, seed);
    // Then
    assert_eq!(String::from("x"), events.lock().unwrap().get("s1").unwrap().value.string_value().unwrap().clone());
}

#[test]
fn string_array_remove_uses_dollar_name() {
    // When
    let (vm_hook, _) = run_with_store(r#"
    setarray a$[0], "hello", "world";
    deletearray a$[0], 1;
    "#, vec![]);
    // Then
    let calls = vm_hook.global_array_native_calls.lock().unwrap();
    assert!(calls.iter().any(|(native, _)| native == "removeitemsglobalarray"));
    assert!(calls.iter().all(|(_, name)| name == "a$"), "{:?}", calls);
}
