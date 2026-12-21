//! The same use-case tests run against both adapters: this is the payoff of the port.

use hexagonal_example::adapters::{file::FileRepo, memory::InMemoryRepo};
use hexagonal_example::application::{AppError, OrderRepository, OrderService, PlaceOrderInput};
use hexagonal_example::domain::{DomainError, OrderId, Status};

fn input(lines: &[(&str, u16)]) -> PlaceOrderInput {
    PlaceOrderInput {
        lines: lines.iter().map(|(s, n)| ((*s).to_owned(), *n)).collect(),
    }
}

fn exercise<R: OrderRepository>(svc: &mut OrderService<R>) {
    let id = svc
        .place_order(&input(&[("PEN", 2), ("INK", 1)]))
        .expect("valid order");
    assert_eq!(svc.get(id).expect("exists").status(), Status::Placed);
    svc.ship(id).expect("ship");
    assert!(matches!(
        svc.ship(id),
        Err(AppError::Domain(DomainError::InvalidTransition { .. }))
    ));
    assert!(matches!(
        svc.place_order(&input(&[("x", 1)])),
        Err(AppError::Domain(DomainError::InvalidSku(_)))
    ));
    assert!(matches!(
        svc.place_order(&input(&[])),
        Err(AppError::Domain(DomainError::EmptyOrder))
    ));
    assert!(matches!(svc.get(OrderId(999)), Err(AppError::NotFound(_))));
}

#[test]
fn in_memory_adapter() {
    exercise(&mut OrderService::new(InMemoryRepo::default()));
}

#[test]
fn file_adapter_and_durability_across_reopen() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("orders.log");
    let mut svc = OrderService::new(FileRepo::open(&path).expect("open"));
    exercise(&mut svc);
    drop(svc);

    let svc = OrderService::new(FileRepo::open(&path).expect("reopen"));
    let first = svc.get(OrderId(1)).expect("persisted");
    assert_eq!(
        first.status(),
        Status::Shipped,
        "last record wins on replay"
    );
    assert_eq!(first.lines().len(), 2);
}

#[test]
fn corrupt_log_is_reported_not_ignored() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("orders.log");
    std::fs::write(&path, "1|P|PEN*2\nnot a record\n").expect("write");
    let err = FileRepo::open(&path).expect_err("corrupt");
    assert_eq!(err.to_string(), "storage error: corrupt record on line 2");
}
