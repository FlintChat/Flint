# Windows certificate rotation

The Windows VM now has a new non-exportable RSA 3072 Code Signing certificate. Existing Flint helpers may trust only the previous publisher thumbprint, so a package signed by the new certificate cannot be consumed automatically by those helpers.

The release workflow fails closed unless the repository variable `FLINT_WINDOWS_CERT_ROTATION_ACCEPTED` is set to `true`. The operator must install the transition package manually on existing Windows clients, verify the new helper trusts the new thumbprint, and then keep the variable enabled for subsequent releases.

New VM thumbprint

```text
3D7149FD66EA7AE23FA2EFFFC65DD20708064832
```

The private key remains non-exportable in the VM CurrentUser certificate store.


## Manual transition steps

Before installing the transition package on an existing Windows client, export the public certificate from the VM and import that exact `.cer` file into both stores for the user who runs Flint:

```powershell
Import-Certificate -FilePath .\Flint-Private-Release.cer -CertStoreLocation Cert:\CurrentUser\Root
Import-Certificate -FilePath .\Flint-Private-Release.cer -CertStoreLocation Cert:\CurrentUser\TrustedPublisher
Get-ChildItem Cert:\CurrentUser\Root,Cert:\CurrentUser\TrustedPublisher | Where-Object Thumbprint -eq '3D7149FD66EA7AE23FA2EFFFC65DD20708064832'
```

Verify the thumbprint matches exactly before launching the transition installer. The installer does not import trust automatically.
