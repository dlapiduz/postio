use tokio::sync::watch;

const SERVICE: &str = "org.freedesktop.login1";
const PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Power {
    Awake,
    Asleep,
}

pub fn power(preparing_for_sleep: bool) -> Power {
    if preparing_for_sleep {
        Power::Asleep
    } else {
        Power::Awake
    }
}

pub async fn follow(sink: watch::Sender<Power>) {
    let Ok(connection) = zbus::Connection::system().await else {
        return;
    };
    let Ok(proxy) = zbus::Proxy::new(&connection, SERVICE, PATH, MANAGER).await else {
        return;
    };
    let Ok(signals) = proxy.receive_signal("PrepareForSleep").await else {
        return;
    };
    let mut signals = std::pin::pin!(signals);
    while let Some(signal) = crate::network::next(signals.as_mut()).await {
        let Ok(preparing) = signal.body().deserialize::<bool>() else {
            continue;
        };
        if sink.send(power(preparing)).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logind_says_true_before_sleeping_and_false_on_waking() {
        assert_eq!(power(true), Power::Asleep);
        assert_eq!(power(false), Power::Awake);
    }
}
