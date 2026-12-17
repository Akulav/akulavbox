# Values made by the Node server (10.x), for the unit tests

Test data only, made with test keys: the unit tests prove the Rust server reads what the Node server wrote.

- `node-token.txt`: a JWT signed by Node's `jsonwebtoken` with the secret `test-secret-0123456789` (`auth.rs`).
- `node-sealed.txt`: a setting sealed by Node (`v1:`, AES-256-GCM) with a test `MASTER_KEY` (`settings.rs`).
- `node-ctr.txt`: AES-256-CTR output of Node's `crypto` with a test key and IV (`trove/crypto.rs`).

Don't change them: they stand for what real 10.x servers hold.
