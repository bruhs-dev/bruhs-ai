use super::WhenExpr;

#[derive(Clone)]
pub enum Change {
    Condition,
    Group,
    Negate,
    Operator,
    Remove,
    Variable(String),
}

pub fn default_node(group: bool) -> WhenExpr {
    let flag = WhenExpr::Flag("terminalFocus".into());
    if group {
        WhenExpr::Or(
            Box::new(flag.clone()),
            Box::new(WhenExpr::Not(Box::new(flag))),
        )
    } else {
        flag
    }
}

pub fn change_node(node: WhenExpr, path: &[bool], change: Change) -> Option<WhenExpr> {
    use WhenExpr::{And, Flag, Not, Or};
    if let Some((&right, tail)) = path.split_first() {
        if let Not(inner) = node {
            return change_node(*inner, path, change).map(|n| Not(Box::new(n)));
        }
        let either = matches!(node, Or(..));
        let (left, rhs) = match node {
            And(l, r) | Or(l, r) => (l, r),
            other => return Some(other),
        };
        let (target, keep) = if right { (rhs, left) } else { (left, rhs) };
        let Some(updated) = change_node(*target, tail, change) else {
            return Some(*keep);
        };
        let (l, r) = if right {
            (keep, Box::new(updated))
        } else {
            (Box::new(updated), keep)
        };
        return Some(if either { Or(l, r) } else { And(l, r) });
    }
    match change {
        Change::Negate => Some(match node {
            Not(inner) => *inner,
            other => Not(Box::new(other)),
        }),
        Change::Remove => None,
        change if matches!(node, Not(_)) => {
            let Not(inner) = node else { unreachable!() };
            change_node(*inner, &[], change).map(|n| Not(Box::new(n)))
        }
        Change::Variable(name) => Some(Flag(name)),
        Change::Operator => Some(match node {
            And(l, r) => Or(l, r),
            Or(l, r) => And(l, r),
            other => other,
        }),
        Change::Condition | Change::Group => {
            let child = Box::new(default_node(matches!(change, Change::Group)));
            Some(if matches!(node, Or(..)) {
                Or(Box::new(node), child)
            } else {
                And(Box::new(node), child)
            })
        }
    }
}
