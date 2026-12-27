# Flint CodeRabbit configuration

Checks for the root `.coderabbit.yaml` in this commit.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python -c 'import yaml; r=yaml.safe_load(open(\".coderabbit.yaml\"))[\"reviews\"]; a=r[\"auto_review\"]; assert a[\"enabled\"] and a[\"auto_incremental_review\"] and not a[\"drafts\"] and not r[\"auto_approvals\"][\"enabled\"] and len(r[\"path_instructions\"])==6 and a[\"base_branches\"]==[\"^main$\",\"^integration$\"]'",
      "environment": "Linux, Python and PyYAML 6.0.3",
      "result": "PASS",
      "source": "self-reported",
      "artifact": ".coderabbit.yaml"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "NOT RUN — parse .coderabbit.yaml",
      "environment": "Windows",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none",
      "reason": "Configuration only. No Windows runner in local validation."
    }
  ],
  "limitations": [
    "Local syntax and policy assertions only. Hosted CodeRabbit behavior and CI not verified."
  ]
}
```
