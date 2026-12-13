use tauri::{AppHandle, Manager};

use crate::browser::manager::BrowserTabManager;
use crate::browser::types::BrowserError;

pub const MEDIA_HOOK_INIT_SCRIPT: &str = r#"(function() {
  if (window.__DARKHORSE_MEDIA_HOOKED__) return;
  window.__DARKHORSE_MEDIA_HOOKED__ = true;
  window.__DARKHORSE_MUTED__ = Boolean(window.__DARKHORSE_MUTED__);
  const contexts = new Set();
  const suspendedByHook = new Set();
  let observer = null;
  let observerTimer = null;

  async function suspendCtx(ctx) {
    if (typeof ctx.suspend !== "function") return;
    try {
      await ctx.suspend();
      suspendedByHook.add(ctx);
    } catch (_) {}
  }

  async function resumeCtx(ctx) {
    if (typeof ctx.resume !== "function") return;
    try {
      await ctx.resume();
      suspendedByHook.delete(ctx);
    } catch (_) {}
  }

  function wrapAudioContext(name) {
    const Orig = window[name];
    if (typeof Orig !== "function") return;
    const Wrapped = function(...args) {
      const ctx = new Orig(...args);
      contexts.add(ctx);
      if (window.__DARKHORSE_MUTED__) {
        suspendCtx(ctx);
      }
      return ctx;
    };
    Wrapped.prototype = Orig.prototype;
    try {
      Object.defineProperty(Wrapped, "prototype", { value: Orig.prototype });
    } catch (_) {}
    try {
      Object.defineProperty(window, name, { value: Wrapped, configurable: true, writable: true });
    } catch (_) {}
  }

  wrapAudioContext("AudioContext");
  wrapAudioContext("webkitAudioContext");

  function muteElement(el) {
    try {
      el.muted = true;
    } catch (_) {}
  }

  function applyMediaMute(muted) {
    document.querySelectorAll("audio, video").forEach((el) => {
      try {
        el.muted = muted;
      } catch (_) {}
    });
    contexts.forEach((ctx) => {
      if (muted) {
        suspendCtx(ctx);
      } else if (suspendedByHook.has(ctx)) {
        resumeCtx(ctx);
      }
    });
  }

  window.__darkhorseSetMuted = function(muted) {
    window.__DARKHORSE_MUTED__ = Boolean(muted);
    applyMediaMute(window.__DARKHORSE_MUTED__);
  };

  function isMediaNode(node) {
    return node.nodeType === 1 && (node.tagName === "AUDIO" || node.tagName === "VIDEO");
  }

  function muteAddedNodes(node) {
    if (isMediaNode(node)) {
      muteElement(node);
      return;
    }
    if (node.querySelectorAll) {
      node.querySelectorAll("audio, video").forEach(muteElement);
    }
  }

  function handleMutations(records) {
    if (!window.__DARKHORSE_MUTED__) return;
    for (const record of records) {
      record.addedNodes.forEach(muteAddedNodes);
    }
  }

  function startObserving() {
    if (observer || !document.documentElement) return;
    observer = new MutationObserver(handleMutations);
    observer.observe(document.documentElement, { childList: true, subtree: true });
    if (window.__DARKHORSE_MUTED__) {
      applyMediaMute(true);
    }
  }

  function scheduleObserving() {
    if (observer || observerTimer !== null) return;
    observerTimer = window.setTimeout(() => {
      observerTimer = null;
      startObserving();
      if (!observer) scheduleObserving();
    }, 50);
  }

  if (document.documentElement) {
    startObserving();
  } else {
    window.addEventListener("DOMContentLoaded", startObserving, { once: true });
    scheduleObserving();
  }
})();"#;

pub fn build_mute_script(muted: bool) -> String {
    let flag = if muted { "true" } else { "false" };
    format!(
        "(function(){{window.__DARKHORSE_MUTED__={flag};if(typeof window.__darkhorseSetMuted==='function'){{window.__darkhorseSetMuted({flag});}}else{{document.querySelectorAll('audio,video').forEach(function(el){{try{{el.muted={flag};}}catch(_){{}}}});}}}})();"
    )
}

pub fn apply_webview_mute(app: &AppHandle, tab_id: &str, muted: bool) -> Result<(), BrowserError> {
    let label = BrowserTabManager::webview_label(tab_id);
    let Some(win) = app.get_webview_window(&label) else {
        return Err(BrowserError::WebviewUnavailable {
            tab_id: tab_id.to_owned(),
            label,
        });
    };

    #[cfg(target_os = "linux")]
    {
        win.with_webview(move |webview| {
            use webkit2gtk::WebViewExt;
            webview.inner().set_is_muted(muted);
        })
        .map_err(|err| BrowserError::NativeMuteFailed {
            label: label.clone(),
            platform: "linux-webkit2gtk",
            reason: err.to_string(),
        })?;
    }

    #[cfg(target_os = "windows")]
    let platform = "windows-webview2";

    #[cfg(target_os = "macos")]
    let platform = "macos-wkwebview";

    #[cfg(target_os = "linux")]
    let platform = "linux-webkit2gtk";

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    let platform = "unknown";

    win.eval(build_mute_script(muted))
        .map_err(|err| BrowserError::NativeMuteFailed {
            label,
            platform,
            reason: err.to_string(),
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::browser::mute::build_mute_script;

    #[test]
    fn mute_script_encodes_boolean_flag() {
        let muted = build_mute_script(true);
        assert!(muted.contains("__DARKHORSE_MUTED__=true"));
        assert!(muted.contains("__darkhorseSetMuted(true)"));

        let unmuted = build_mute_script(false);
        assert!(unmuted.contains("__DARKHORSE_MUTED__=false"));
        assert!(unmuted.contains("__darkhorseSetMuted(false)"));
    }
}
