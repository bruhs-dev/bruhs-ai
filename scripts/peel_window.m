#import <AppKit/AppKit.h>

// Only linked into the disposable native timing fixture. Keep its window
// in the active Space without repeatedly taking keyboard focus on restarts.
__attribute__((constructor))
static void showTimingWindow(void) {
    [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationDidFinishLaunchingNotification
        object:nil queue:nil usingBlock:^(NSNotification *note) {
        for (NSWindow *window in NSApp.windows) {
            if (![window.title isEqualToString:@"Peel latency"]) continue;
            [window orderOut:nil];
            [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
            window.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                                        NSWindowCollectionBehaviorCanJoinAllApplications |
                                        NSWindowCollectionBehaviorFullScreenAuxiliary;
            window.level = NSFloatingWindowLevel;
            window.hidesOnDeactivate = NO;
            NSRect desktop = NSScreen.mainScreen.visibleFrame;
            [window setFrameTopLeftPoint:NSMakePoint(NSMaxX(desktop) - NSWidth(window.frame), NSMaxY(desktop))];
            [window orderFrontRegardless];
        }
    }];
}
