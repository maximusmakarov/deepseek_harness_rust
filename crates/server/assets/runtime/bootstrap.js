/* dshr shared host runtime (tier B PoC): the module table every opted-in
 * client-half frame gets before its bundle. React/ReactDOM UMD builds are
 * concatenated above this file by the server route; this glue publishes the
 * reference module ids in window.__DSHR_MODULES__, including a jsx-runtime shim
 * built on React.createElement (the UMD build ships no jsx-runtime module).
 * A plugin-shipped dsh.client.runtime runs afterwards and may override entries. */
(function () {
  var React = window.React;
  var ReactDOM = window.ReactDOM;
  if (!React || !ReactDOM) {
    throw new Error("dshr shared runtime: React UMD did not publish window.React/window.ReactDOM");
  }
  function jsx(type, props, key) {
    var next = {};
    if (props) {
      for (var name in props) next[name] = props[name];
    }
    if (key !== undefined) next.key = key;
    return React.createElement(type, next);
  }
  var jsxRuntime = { jsx: jsx, jsxs: jsx, Fragment: React.Fragment };
  // @deepseek-ai/dsh-client-store subset: framework-free snapshot stores and the
  // defineStore shell used by slot store seats (reference packages/client/store).
  // zustand/immer semantics are reproduced with a plain deep-copied draft. A
  // store that declares `persist` keeps its snapshot in the shell's page storage
  // through the bridge adapter (`window.__DSHR_STORAGE__`): the frame itself has
  // an opaque origin and therefore no storage of its own.
  var STORE_WRITE_DELAY_MS = 120;

  function storeStorage() {
    var adapter = window.__DSHR_STORAGE__;
    if (!adapter || typeof adapter.read !== "function") return null;
    if (typeof adapter.write !== "function" || typeof adapter.remove !== "function") return null;
    return adapter;
  }

  function persistKeyOf(spec) {
    var persist = spec && spec.persist;
    if (typeof persist === "string") return persist || null;
    if (persist && typeof persist === "object" && typeof persist.key === "string" && persist.key) {
      return persist.key;
    }
    return null;
  }

  function reportStorageError(error) {
    if (window.console) console.warn("[dshr-store] persistence failed:", error);
  }

  function shallowEqual(a, b) {
    if (Object.is(a, b)) return true;
    if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) return false;
    var aKeys = Object.keys(a);
    var bKeys = Object.keys(b);
    if (aKeys.length !== bKeys.length) return false;
    return aKeys.every(function (key) {
      return Object.prototype.hasOwnProperty.call(b, key) && Object.is(a[key], b[key]);
    });
  }

  function createSnapshotStore(initial) {
    var state = initial;
    var listeners = new Set();
    return {
      getSnapshot: function () {
        return state;
      },
      subscribe: function (listener) {
        if (typeof listener !== "function") return function () {};
        listeners.add(listener);
        return function () {
          listeners.delete(listener);
        };
      },
      set: function (next) {
        state = next;
        listeners.forEach(function (listener) {
          try {
            listener();
          } catch (error) {
            console.error("[dshr-store] subscriber failed:", error);
          }
        });
      },
      update: function (mutator) {
        var draft;
        try {
          draft = JSON.parse(JSON.stringify(state));
        } catch (error) {
          draft = Object.assign({}, state);
        }
        mutator(draft);
        state = draft;
        listeners.forEach(function (listener) {
          try {
            listener();
          } catch (error) {
            console.error("[dshr-store] subscriber failed:", error);
          }
        });
      },
    };
  }

  function defineStore(spec) {
    var shared = new Map();
    var baseKey = persistKeyOf(spec);
    // One storage key per scope: a session-scoped store keeps its own document,
    // exactly like the reference `persist` name plus the scope key.
    function storageKey(scopeKey) {
      if (!baseKey) return null;
      return scopeKey === undefined ? baseKey : baseKey + ":" + String(scopeKey);
    }
    function create(scopeKey) {
      var cacheKey = scopeKey === undefined ? "root" : String(scopeKey);
      if (shared.has(cacheKey)) return shared.get(cacheKey);
      var store = createSnapshotStore(spec.init());
      var actions = {};
      var key = storageKey(scopeKey);
      var adapter = key === null ? null : storeStorage();
      // A local mutation wins over a stored snapshot that arrives late: the
      // plugin already acted on its initial state.
      var dirty = false;
      var timer = null;
      function flush() {
        timer = null;
        if (!adapter) return;
        var snapshot;
        try {
          snapshot = JSON.stringify(store.getSnapshot());
        } catch (error) {
          reportStorageError(error);
          return;
        }
        try {
          var pending = adapter.write(key, snapshot);
          if (pending && typeof pending.catch === "function") pending.catch(reportStorageError);
        } catch (error) {
          reportStorageError(error);
        }
      }
      function schedule() {
        dirty = true;
        if (!adapter || timer !== null) return;
        timer = setTimeout(flush, STORE_WRITE_DELAY_MS);
      }
      function hydrate(value) {
        if (dirty || typeof value !== "string" || value === "") return;
        var parsed;
        try {
          parsed = JSON.parse(value);
        } catch (error) {
          reportStorageError(error);
          return;
        }
        if (parsed && typeof parsed === "object") store.set(parsed);
      }
      Object.keys(spec.actions || {}).forEach(function (name) {
        actions[name] = function () {
          var args = Array.prototype.slice.call(arguments);
          store.update(function (draft) {
            spec.actions[name].apply(null, [draft].concat(args));
          });
          schedule();
        };
      });
      var instance = {
        actions: actions,
        getSnapshot: store.getSnapshot,
        subscribe: store.subscribe,
        clearPersisted: function () {
          dirty = true;
          if (timer !== null) {
            clearTimeout(timer);
            timer = null;
          }
          if (!adapter) return;
          try {
            var pending = adapter.remove(key);
            if (pending && typeof pending.catch === "function") pending.catch(reportStorageError);
          } catch (error) {
            reportStorageError(error);
          }
        },
      };
      shared.set(cacheKey, instance);
      if (adapter) {
        try {
          var read = adapter.read(key);
          if (read && typeof read.then === "function") read.then(hydrate).catch(reportStorageError);
        } catch (error) {
          reportStorageError(error);
        }
      }
      return instance;
    }
    return { spec: spec, create: create };
  }

  window.__DSHR_MODULES__ = Object.assign(window.__DSHR_MODULES__ || {}, {
    "react": React,
    "react/jsx-runtime": jsxRuntime,
    "react/jsx-dev-runtime": { jsx: jsx, jsxs: jsx, jsxDEV: jsx, Fragment: React.Fragment },
    "react-dom": ReactDOM,
    "react-dom/client": ReactDOM,
    "@deepseek-ai/dsh-client-store": {
      shallowEqual: shallowEqual,
      createSnapshotStore: createSnapshotStore,
      defineStore: defineStore,
    },
  });
})();
