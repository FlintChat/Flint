# Windows release signer

The private Flint release workflow uses the self-hosted, windows, x64, lint-release labels for signing jobs. The private Windows runner is hosted by the lint-windows-runner VM on the server and is registered as lint-signer-server in Nyxaa-UXdrozd/Flint-release.

The former local Flint Signer Runner scheduled task is disabled. The local runner directory is retained only as a rollback copy. The one-time public provisioning workflow and its temporary token were removed after the server runner registration was verified.
