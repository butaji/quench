//! The edge supplies targets, argument homes and representations. The
//! invocation row consumes a provisioned site exactly once.
use super::super::Invocation;
use core::ops::ControlFlow;

pub struct Binding<T, W, R> {
    site: Invocation,
    action: Action<T, W, R>,
}

enum Action<T, W, R> {
    Call(T, Vec<W>, ResultHome<W, R>),
    Line {
        values: Vec<(T, W)>,
        space: T,
        end: T,
    },
}

pub enum ResultHome<W, R> {
    Diverges,
    Receiver(W, R),
    Returned(Option<R>),
}

impl<T: Copy, W, R> Binding<T, W, R> {
    pub fn new(site: Invocation, target: T, args: Vec<W>, result: ResultHome<W, R>) -> Self {
        Self {
            site,
            action: Action::Call(target, args, result),
        }
    }

    pub fn line(site: Invocation, values: Vec<(T, W)>, space: T, end: T) -> Self {
        Self {
            site,
            action: Action::Line { values, space, end },
        }
    }

    pub fn invoke(
        self,
        site: &Invocation,
        mut call: impl FnMut(T, &[W]) -> Option<W>,
    ) -> Option<ControlFlow<(), Option<(W, R)>>> {
        if self.site != *site || site.forwards {
            return None;
        }
        let value = match self.action {
            Action::Call(target, args, home) => {
                let returned = call(target, &args);
                match home {
                    ResultHome::Diverges => return Some(ControlFlow::Break(())),
                    ResultHome::Receiver(word, rep) => Some((word, rep)),
                    ResultHome::Returned(Some(rep)) => Some((returned?, rep)),
                    ResultHome::Returned(None) => None,
                }
            }
            Action::Line { values, space, end } => {
                for (i, (target, word)) in values.into_iter().enumerate() {
                    if i != 0 {
                        call(space, &[]);
                    }
                    call(target, &[word]);
                }
                call(end, &[]);
                None
            }
        };
        Some(ControlFlow::Continue(value))
    }
}
