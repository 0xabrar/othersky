// KWin activates a layer when it asks for keys, but leaves it active after release.
let previous = workspace.activeWindow;
workspace.windowActivated.connect(function(w) {
    if (w && w.pid !== @pid@) previous = w;
});
// A pending call lets othersky ask at the instant of input, without polling.
function next(answer) {
    callDBus("@bus@", "/Othersky", "org.othersky.Windows", "Next", answer, function(request) {
        if (!request) return;
        if (request === "idle") return next("ready");
        if (request === "restore") {
            const active = workspace.activeWindow;
            if (active && active.pid === @pid@ && previous && !previous.deleted &&
                !previous.minimized && (previous.onAllDesktops || previous.desktops.includes(workspace.currentDesktop)))
                workspace.activeWindow = previous;
            return next("ready");
        }
        let point = JSON.parse(request);
        let w = point ? workspace.windowAt({x: point[0], y: point[1]}, 1)[0] : workspace.activeWindow;
        if (!w) return next("nothing");
        if (w.pid === @pid@ && !w.normalWindow) return next("unknown");
        let id = w.resourceClass || w.desktopFileName;
        next(id ? "app:" + id : "unknown");
    });
}
if (typeof workspace.windowAt === "function" && workspace.activeWindow !== undefined)
    next("ready");
