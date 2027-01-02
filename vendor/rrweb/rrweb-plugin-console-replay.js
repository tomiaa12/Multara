(function () {
  'use strict';

  var __defProp = Object.defineProperty;
  var __defNormalProp = (obj, key, value) => key in obj ? __defProp(obj, key, { enumerable: true, configurable: true, writable: true, value }) : obj[key] = value;
  var __publicField = (obj, key, value) => __defNormalProp(obj, typeof key !== "symbol" ? key + "" : key, value);

  const PLUGIN_NAME = "rrweb/console@1";
  var EventType = /* @__PURE__ */ ((EventType2) => {
    EventType2[EventType2["DomContentLoaded"] = 0] = "DomContentLoaded";
    EventType2[EventType2["Load"] = 1] = "Load";
    EventType2[EventType2["FullSnapshot"] = 2] = "FullSnapshot";
    EventType2[EventType2["IncrementalSnapshot"] = 3] = "IncrementalSnapshot";
    EventType2[EventType2["Meta"] = 4] = "Meta";
    EventType2[EventType2["Custom"] = 5] = "Custom";
    EventType2[EventType2["Plugin"] = 6] = "Plugin";
    EventType2[EventType2["Asset"] = 7] = "Asset";
    return EventType2;
  })(typeof EventType !== 'undefined' ? EventType : {});
  var IncrementalSource = /* @__PURE__ */ ((IncrementalSource2) => {
    IncrementalSource2[IncrementalSource2["Log"] = 11] = "Log";
    return IncrementalSource2;
  })(typeof IncrementalSource !== 'undefined' ? IncrementalSource : {});

  const ORIGINAL_ATTRIBUTE_NAME = "__rrweb_original__";
  const defaultLogConfig = {
    level: ["assert","clear","count","countReset","debug","dir","dirxml","error","group","groupCollapsed","groupEnd","info","log","table","time","timeEnd","timeLog","trace","warn"],
    replayLogger: void 0
  };

  class LogReplayPlugin {
    constructor(config) {
      __publicField(this, "config");
      this.config = Object.assign({}, defaultLogConfig, config);
    }
    getConsoleLogger() {
      const replayLogger = {};
      for (const level of this.config.level) {
        if (level === "trace") {
          replayLogger[level] = (data) => {
            const logger = console.log[ORIGINAL_ATTRIBUTE_NAME] ? console.log[ORIGINAL_ATTRIBUTE_NAME] : console.log;
            logger(...data.payload.map((s) => JSON.parse(s)), this.formatMessage(data));
          };
        } else {
          replayLogger[level] = (data) => {
            const logger = console[level][ORIGINAL_ATTRIBUTE_NAME] ? console[level][ORIGINAL_ATTRIBUTE_NAME] : console[level];
            logger(...data.payload.map((s) => JSON.parse(s)), this.formatMessage(data));
          };
        }
      }
      return replayLogger;
    }
    formatMessage(data) {
      if (data.trace.length === 0) return "";
      const stackPrefix = "\n\tat ";
      return stackPrefix + data.trace.join(stackPrefix);
    }
  }

  const getReplayConsolePlugin = (options) => {
    const replayLogger = (options && options.replayLogger) || new LogReplayPlugin(options).getConsoleLogger();
    return {
      handler(event, _isSync, context) {
        let logData = null;
        if (event.type === 3 /* IncrementalSnapshot */ && event.data.source === 11 /* Log */) {
          logData = event.data;
        } else if (event.type === 6 /* Plugin */ && event.data.plugin === PLUGIN_NAME) {
          logData = event.data.payload;
        }
        if (logData) {
          try {
            if (typeof replayLogger[logData.level] === "function") {
              replayLogger[logData.level](logData);
            }
          } catch (error) {
            if (context.replayer.config.showWarning) {
              console.warn(error);
            }
          }
        }
      }
    };
  };

  // 挂载到已有的 rrwebReplay 全局对象
  if (typeof window !== 'undefined') {
    window.rrwebReplay = window.rrwebReplay || {};
    window.rrwebReplay.getReplayConsolePlugin = getReplayConsolePlugin;
  }
})();
