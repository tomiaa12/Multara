# Multara rrweb assets

Copied from fsw-service-koa-web-engineering. Playback uses the five assets in
apps/koa/screen-replay/lib. The recorder bundles the modules loaded by
packages/eruda/src/ScreenRecord/loadRrweb.js for Playwright addInitScript.
To refresh it, run in the ScreenRecord/lib directory with esbuild on PATH:

    echo 'export {record} from "./record.js";export {pack} from "./packer.js";export {getRecordConsolePlugin} from "./console-record.js";' | esbuild --bundle --global-name=rrweb --minify --outfile=recorder.js

Console plugin events are redacted by the local driver before storage.
Upstream rrweb and rrweb-player are MIT licensed.
