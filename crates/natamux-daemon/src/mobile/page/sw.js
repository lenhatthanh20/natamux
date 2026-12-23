"use strict";
// The service worker of the phone page. It only shows alerts: it holds no files and answers no request.
// A push has no content, so the text is always the same and names no task.
self.addEventListener("push", (e) => {
  // iOS ends the alerts of a page that takes a push and shows nothing, so this always shows one.
  e.waitUntil(self.registration.showNotification("A task needs you", {
    body: "Open Natamux to answer.", icon: "icon.png", tag: "waits", renotify: true,
  }));
});
self.addEventListener("notificationclick", (e) => {
  e.notification.close();
  e.waitUntil(self.clients.matchAll({ type: "window", includeUncontrolled: true })
    .then((open) => (open.length ? open[0].focus() : self.clients.openWindow("/"))));
});
