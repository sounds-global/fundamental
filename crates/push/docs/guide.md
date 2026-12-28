Send a first push: make a key pair, configure it, subscribe a browser and send.

# Make a key pair

A push service knows an app by its VAPID key pair (RFC 8292). Make one pair per environment and
keep it: a browser's subscription takes messages from the key it was made with and no other, so a
new pair ends every subscription.

```rust
use fundamental_push::{WebPushSender, WebPushSettings, generate_vapid_key};

# fn main() -> Result<(), Box<dyn std::error::Error>> {
let private_key = generate_vapid_key()?;
println!("private key, for the secret store: {}", private_key.expose());

let settings = WebPushSettings::new(private_key, "mailto:push@example.com");
let sender = WebPushSender::new(&settings)?;
println!("public key, for the browser: {}", sender.public_key());
# Ok(())
# }
```

Run this once, by hand, and store the private key as a secret. The public key follows from it and
is not secret. A key pair that another Web Push tool made works too, when its private key is the 32
bytes of a P-256 key in base64url.

# Configure it

Put the settings in a section of your own in `fun.toml`. The key itself comes from the environment,
which in development `.dev.vars` fills:

```toml
[custom.push]
private_key = "${VAPID_PRIVATE_KEY}"
contact = "mailto:push@example.com"
# timeout_secs = 10
```

The contact is where a push service reaches you when your messages cause trouble: a `mailto:` or
`https:` address.

# Subscribe a browser

Give the page the sender's `public_key()`. Once the person has agreed, the browser subscribes with
it:

```js
const subscription = await registration.pushManager.subscribe({
  userVisibleOnly: true,
  applicationServerKey: publicKey,
});
// Send JSON.stringify(subscription) to the app.
```

The app checks that text with [`PushSubscription::from_json`](crate::PushSubscription::from_json)
and stores it with the person it belongs to.

# Send

Make one [`WebPushSender`](crate::WebPushSender) when the app starts and use it for every message.

```rust,no_run
use fundamental_config::AppSettings;
use fundamental_push::{
    PushMessage, PushOutcome, PushSender, PushServiceHosts, PushSubscription, WebPushSender,
    WebPushSettings,
};
use std::time::Duration;

# async fn first_push(stored: &str) -> Result<(), Box<dyn std::error::Error>> {
let app = AppSettings::load("main")?;
let settings: WebPushSettings = app.config().custom.section("push")?;
let sender = WebPushSender::new(&settings)?;

let subscription = PushSubscription::from_json(stored, &PushServiceHosts::default())?;
let message = PushMessage::new(b"Your order is on its way".to_vec(), Duration::from_secs(3600))?;
match sender.send(&subscription, &message).await? {
    PushOutcome::Delivered => {}
    PushOutcome::Gone => { /* delete the subscription */ }
    PushOutcome::Refused => { /* sending it again will not help; the log says why */ }
    PushOutcome::TryAgain { after } => { /* send it again, no sooner than `after` */ }
}
# Ok(())
# }
```

The sender sends once. Send from a job, so that `TryAgain` is the job's retry. The payload reaches
the page's service worker as its `push` event, and the service worker shows it.

The sender connects to the push services directly, without a proxy, and refuses one whose host
resolves to a private or local network.
