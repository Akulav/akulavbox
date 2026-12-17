# Fixtures made by AkulavBox 10.0 (the Node server)

`npm run check` upgrades these with the Rust server, to prove that 10.x instances and backups carry over.

- `node-10/`: a data folder as 10.0 left it (schema 16), made with the Node data layer:
  - accounts `admin` and `bob`, both with the password `admin`;
  - Trove files: `Docs/notes.txt` ("secret notes from node"), a shared `shared.txt` (link `/shared/abcdef0123456789abcdef01`), a song with details in a playlist ("Mix"), a file in the trash, and `bob.txt` of bob;
  - saved download cookies for youtube.com;
  - two Tick tasks ("Water the plants", "Pay rent");
  - e-Management and Purse folders, which 11.0 deletes.
  
  `MASTER_KEY=0123456789abcdef0123456789abcdef`.
- `node-10.akbx`: a full backup of that folder made by 10.0, passphrase `correct horse battery`.

These are test keys and test data only. Don't change the files: they stand for what real 10.x servers hold.
