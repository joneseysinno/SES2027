//! Print the active results view through a hidden iframe (Save as PDF in the dialog).

use dioxus::document;

/// Open the system print dialog on a self-contained HTML document.
pub fn print_html(html: &str) {
    let Ok(doc) = serde_json::to_string(html) else {
        return;
    };
    let js = format!(
        r#"(function(){{
  // WebView2 prints the app's own page title in its header: make it SES.
  document.title = 'SES';
  var old = document.getElementById('ses-print-frame'); if (old) old.remove();
  var f = document.createElement('iframe');
  f.id = 'ses-print-frame';
  f.setAttribute('aria-hidden', 'true');
  f.style.cssText = 'position:fixed;right:0;bottom:0;width:0;height:0;border:0;visibility:hidden';
  document.body.appendChild(f);
  var d = f.contentWindow.document; d.open(); d.write({doc}); d.close();
  setTimeout(function(){{ f.contentWindow.focus(); f.contentWindow.print(); }}, 250);
}})();"#
    );
    document::eval(&js);
}
