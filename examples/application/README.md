# Application.cfc lifecycle example

Exercises the request pipeline implemented by `__cf_app_run`:

| hook | behavior in this demo |
| --- | --- |
| `onApplicationStart` | sets `application.booted`, increments `application.starts` |
| `onRequestStart` | increments counter; returns `false` for `abort.cfm` |
| `onRequestEnd` | prints `onRequestEnd:<target>` |
| `onError` | catches throws from `boom.cfm` |
| `onMissingTemplate` | handles a missing page target |
| `getApplicationSettings()` | returns the shared settings bag (`this.name`, …) |

## Run

```sh
./cfrun examples/application/index.cfm   # onApplicationStart + onRequestEnd
./cfrun examples/application/abort.cfm   # onRequestStart returns false
./cfrun examples/application/boom.cfm    # onError catches cfthrow
```

`onMissingTemplate` is covered by the `application_lifecycle_php_smoke` unit test (cfrun requires the entry `.cfm` to exist on disk).