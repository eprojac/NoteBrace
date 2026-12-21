//! Sums up a day of orders and prints what to bake for tomorrow.

use std::collections::BTreeMap;

#[derive(Debug, Clone)]
struct Order {
    customer: String,
    items: Vec<(String, u32)>,
    paid: bool,
}

fn totals(orders: &[Order]) -> BTreeMap<&str, u32> {
    let mut by_item = BTreeMap::new();
    for order in orders.iter().filter(|o| o.paid) {
        for (item, count) in &order.items {
            *by_item.entry(item.as_str()).or_insert(0) += count;
        }
    }
    by_item
}

fn main() {
    let orders = vec![
        Order { customer: "Ada".into(), items: vec![("rye loaf".into(), 2), ("bun".into(), 6)], paid: true },
        Order { customer: "Linus".into(), items: vec![("bun".into(), 12)], paid: true },
        Order { customer: "Grace".into(), items: vec![("croissant".into(), 4)], paid: false },
    ];
    for (item, count) in totals(&orders) {
        println!("{item:>10}: {count}");
    }
}
