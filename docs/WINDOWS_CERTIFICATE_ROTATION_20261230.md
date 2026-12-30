# Windows certificate rotation

The Windows VM now has a new non-exportable RSA 3072 Code Signing certificate. Existing Flint helpers may trust only the previous publisher thumbprint, so a package signed by the new certificate cannot be consumed automatically by those helpers.

The release workflow fails closed unless the repository variable `FLINT_WINDOWS_CERT_ROTATION_ACCEPTED` is set to `true`. The operator must install the transition package manually on existing Windows clients, verify the new helper trusts the new thumbprint, and then keep the variable enabled for subsequent releases.

New VM thumbprint

```text
3D7149FD66EA7AE23FA2EFFFC65DD20708064832
```

The private key remains non-exportable in the VM CurrentUser certificate store.
