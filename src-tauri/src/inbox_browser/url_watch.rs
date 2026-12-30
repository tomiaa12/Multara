//! 监听内置浏览器主页面的地址变化。
//! macOS 的 `on_navigation` 也会收到 iframe 的跳转，且不报告单页路由切换，
//! 所以地址栏改由原生的主页面地址属性驱动。

use tauri::{AppHandle, Webview};

#[cfg(any(target_os = "macos", windows))]
fn report(app: &AppHandle, id: &str, label: &str, raw: &str) {
    let href = url::Url::parse(raw)
        .map(|url| url.to_string())
        .unwrap_or_else(|_| raw.to_string());
    super::emit_navigated(app, id, label, &href);
}

pub fn attach(app: &AppHandle, webview: &Webview, id: &str, label: &str) {
    #[cfg(any(target_os = "macos", windows))]
    {
        let app = app.clone();
        let id = id.to_string();
        let key = label.to_string();
        let result = webview.with_webview(move |platform| {
            let notify = {
                let key = key.clone();
                move |raw: &str| report(&app, &id, &key, raw)
            };
            if let Err(error) = platform_watch::attach(&platform, &key, Box::new(notify)) {
                super::browser_log(&key, &format!("监听地址失败 {error}"));
            }
        });
        if let Err(error) = result {
            super::browser_log(label, &format!("监听地址失败 {error}"));
        }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = (app, webview, id, label);
}

pub fn detach(app: &AppHandle, label: &str) {
    #[cfg(any(target_os = "macos", windows))]
    {
        let key = label.to_string();
        let _ = app.run_on_main_thread(move || platform_watch::detach(&key));
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = (app, label);
}

#[cfg(target_os = "macos")]
mod platform_watch {
    use std::{cell::RefCell, collections::HashMap, ffi::c_void};

    use objc2::{
        define_class, msg_send,
        rc::Retained,
        runtime::{AnyObject, NSObject},
        DefinedClass, MainThreadMarker, MainThreadOnly,
    };
    use objc2_foundation::{
        ns_string, NSDictionary, NSKeyValueChangeKey, NSKeyValueObservingOptions,
        NSObjectNSKeyValueObserverRegistration, NSObjectProtocol, NSString,
    };
    use objc2_web_kit::WKWebView;
    use tauri::webview::PlatformWebview;

    struct Watch {
        webview: Retained<WKWebView>,
        observer: Retained<UrlObserver>,
    }

    thread_local! {
        static WATCHES: RefCell<HashMap<String, Watch>> = RefCell::new(HashMap::new());
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = Box<dyn Fn(&str)>]
        struct UrlObserver;

        unsafe impl NSObjectProtocol for UrlObserver {}

        impl UrlObserver {
            #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
            fn observe(
                &self,
                _key_path: Option<&NSString>,
                object: Option<&AnyObject>,
                _change: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>,
                _context: *mut c_void,
            ) {
                let Some(webview) = object.and_then(|object| object.downcast_ref::<WKWebView>())
                else {
                    return;
                };
                let Some(href) = (unsafe { webview.URL() }).and_then(|url| url.absoluteString())
                else {
                    return;
                };
                (self.ivars())(&href.to_string());
            }
        }
    );

    pub fn attach(
        platform: &PlatformWebview,
        key: &str,
        notify: Box<dyn Fn(&str)>,
    ) -> Result<(), String> {
        let mtm = MainThreadMarker::new().ok_or("not on main thread")?;
        let webview = unsafe { Retained::retain(platform.inner().cast::<WKWebView>()) }
            .ok_or("missing webview")?;
        let observer: Retained<UrlObserver> =
            unsafe { msg_send![super(mtm.alloc::<UrlObserver>().set_ivars(notify)), init] };
        detach(key);
        unsafe {
            webview.addObserver_forKeyPath_options_context(
                &observer,
                ns_string!("URL"),
                NSKeyValueObservingOptions::New,
                std::ptr::null_mut(),
            );
        }
        WATCHES.with(|watches| {
            watches
                .borrow_mut()
                .insert(key.to_string(), Watch { webview, observer });
        });
        Ok(())
    }

    pub fn detach(key: &str) {
        let watch = WATCHES.with(|watches| watches.borrow_mut().remove(key));
        if let Some(watch) = watch {
            unsafe {
                watch
                    .webview
                    .removeObserver_forKeyPath(&watch.observer, ns_string!("URL"));
            }
        }
    }
}

#[cfg(windows)]
mod platform_watch {
    use std::{cell::RefCell, collections::HashMap};

    use tauri::webview::PlatformWebview;
    use webview2_com::{
        take_pwstr, Microsoft::Web::WebView2::Win32::ICoreWebView2, SourceChangedEventHandler,
    };
    use windows::core::PWSTR;

    thread_local! {
        static WATCHES: RefCell<HashMap<String, (ICoreWebView2, i64)>> =
            RefCell::new(HashMap::new());
    }

    pub fn attach(
        platform: &PlatformWebview,
        key: &str,
        notify: Box<dyn Fn(&str)>,
    ) -> Result<(), String> {
        let core = unsafe { platform.controller().CoreWebView2() }.map_err(|e| e.to_string())?;
        let handler = SourceChangedEventHandler::create(Box::new(move |webview, _| {
            if let Some(webview) = webview {
                let mut source = PWSTR::null();
                unsafe { webview.Source(&mut source)? };
                notify(&take_pwstr(source));
            }
            Ok(())
        }));
        detach(key);
        let mut token = 0i64;
        unsafe { core.add_SourceChanged(&handler, &mut token) }.map_err(|e| e.to_string())?;
        WATCHES.with(|watches| {
            watches.borrow_mut().insert(key.to_string(), (core, token));
        });
        Ok(())
    }

    pub fn detach(key: &str) {
        let watch = WATCHES.with(|watches| watches.borrow_mut().remove(key));
        if let Some((core, token)) = watch {
            let _ = unsafe { core.remove_SourceChanged(token) };
        }
    }
}
