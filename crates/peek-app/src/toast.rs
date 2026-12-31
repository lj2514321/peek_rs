use std::time::{Duration, Instant};

use iced::{Subscription, futures::stream};

use crate::messages::Message;

const STATUS_DURATION: Duration = Duration::from_secs(3);

pub enum Toast {
    Hidden,
    Status(String, Instant),
    Error(String),
}

impl Toast {
    pub fn status(text: impl Into<String>) -> Self {
        Self::Status(text.into(), Instant::now() + STATUS_DURATION)
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Hidden => None,
            Self::Status(text, _) | Self::Error(text) => Some(text),
        }
    }

    pub fn timeout(&self) -> Option<Subscription<Message>> {
        let Self::Status(_, deadline) = self else {
            return None;
        };
        // Keep the same one-shot timer across redraws. Replacing the toast cancels it.
        Some(Subscription::run_with(*deadline, |&deadline| {
            stream::once(async move {
                tokio::time::sleep_until(deadline.into()).await;
                Message::ToastExpired(deadline)
            })
        }))
    }

    pub fn expire(&mut self, deadline: Instant) {
        // An old timeout can already be queued when a new message arrives.
        if matches!(self, Self::Status(_, current) if *current == deadline) {
            *self = Self::Hidden;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::subscription::into_recipes;
    use iced::futures::StreamExt;

    #[tokio::test]
    async fn login_status_expires_without_another_user_action() {
        let start = Instant::now();
        let mut toast = Toast::status("登录成功");
        let recipe = into_recipes(toast.timeout().unwrap()).pop().unwrap();
        let mut events = recipe.stream(Box::pin(stream::empty()));
        let event = tokio::time::timeout(Duration::from_secs(5), events.next())
            .await
            .expect("missing toast timeout");
        let Some(Message::ToastExpired(deadline)) = event else {
            panic!("expected a toast expiry");
        };
        assert!(start.elapsed() >= Duration::from_secs(3));
        toast.expire(deadline);
        assert_eq!(toast.text(), None);
        assert!(toast.timeout().is_none());
    }

    #[test]
    fn queued_expiry_cannot_clear_a_replacement_or_an_error() {
        let old = Instant::now();
        let mut toast = Toast::status("已加入收藏");
        toast.expire(old);
        assert_eq!(toast.text(), Some("已加入收藏"));
        toast = Toast::Error("首页加载失败".into());
        assert!(toast.timeout().is_none());
        toast.expire(old);
        assert_eq!(toast.text(), Some("首页加载失败"));
    }
}
