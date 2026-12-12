#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#import <objc/message.h>

// The isolated browser process owns its AppKit event loop.
@protocol CrAppProtocol
- (BOOL)isHandlingSendEvent;
@end
@protocol CrAppControlProtocol <CrAppProtocol>
- (void)setHandlingSendEvent:(BOOL)value;
@end
@protocol CefAppProtocol <CrAppControlProtocol>
@end
static BOOL inEvent;
void dog_cef_layout(void *handle, int x, int y, int w, int h) {
    NSView *view = (__bridge NSView*)handle;
    NSView *parent = view.superview;
    if (!parent || w<=0 || h<=0) { view.hidden = YES; return; }
    NSRect frame = NSMakeRect(x, parent.isFlipped ? y : NSHeight(parent.bounds)-y-h, w,h);
    view.frame = NSIntersectionRect(frame, parent.bounds);
    view.hidden = NO;
}
@interface DogApplication : NSApplication<CefAppProtocol>
@end
@implementation DogApplication
- (BOOL)isHandlingSendEvent {return inEvent;}
- (void)setHandlingSendEvent:(BOOL)value {inEvent=value;}
- (void)sendEvent:(NSEvent*)event {
    BOOL previous=inEvent;
    inEvent=YES;
    @try {[super sendEvent:event];} @finally {inEvent=previous;}
}
@end
int dog_cef_prepare(void) { return [DogApplication sharedApplication]!=nil; }
@interface DogPanel : NSPanel
@property(nonatomic) NSInteger ownerWindow;
@property(nonatomic) pid_t ownerPid;
@end
@implementation DogPanel
- (BOOL)canBecomeKeyWindow {return YES;}
// Clicking a toolbar control can raise the other process's window without
// changing our ordered-in flag. Restore only when that exact window covers
// the panel. Never raise it over another application or a modal window.
- (void)restoreOrder {
    if (!self.ownerWindow) return;
    NSPoint center = NSMakePoint(NSMidX(self.frame), NSMidY(self.frame));
    if (!self.visible || [NSWindow windowNumberAtPoint:center belowWindowWithWindowNumber:0] == self.ownerWindow) {
        [self orderWindow:NSWindowAbove relativeTo:self.ownerWindow];
    }
}
- (void)occlusionChanged:(NSNotification *)notification {
    if (self.visible && !(self.occlusionState & NSWindowOcclusionStateVisible)
        && NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier == self.ownerPid) {
        [self restoreOrder];
    }
}
@end
static DogPanel *panel;
void *dog_cef_parent(void) {
    panel = [[DogPanel alloc] initWithContentRect:NSMakeRect(0,0,800,600)
        styleMask:NSWindowStyleMaskBorderless|NSWindowStyleMaskNonactivatingPanel
        backing:NSBackingStoreBuffered defer:NO];
    [NSNotificationCenter.defaultCenter addObserver:panel selector:@selector(occlusionChanged:)
        name:NSWindowDidChangeOcclusionStateNotification object:panel];
    panel.hasShadow=NO;
    panel.hidesOnDeactivate=NO;
    panel.releasedWhenClosed=NO;
    panel.collectionBehavior=NSWindowCollectionBehaviorFullScreenAuxiliary|NSWindowCollectionBehaviorMoveToActiveSpace;
    return (__bridge void*)panel.contentView;
}
int dog_cef_place(int x,int y,int w,int h,int owner,int number) {
    int active=NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
    if (w<=0 || h<=0 || (active!=owner && active!=NSProcessInfo.processInfo.processIdentifier)){
        panel.ownerWindow = 0;
        if(panel.visible)[panel orderOut:nil];
        return 0;
    }
    NSRect rect=NSMakeRect(x,NSMaxY(NSScreen.screens.firstObject.frame)-y-h,w,h);
    if (!NSEqualRects(panel.frame,rect)) [panel setFrame:rect display:YES];
    panel.ownerPid = owner;
    panel.ownerWindow = number;
    [panel restoreOrder];
    return panel.visible && (panel.occlusionState & NSWindowOcclusionStateVisible);
}
void dog_cef_events(void) {
    @autoreleasepool {
        NSEvent *event;
        while ((event=[NSApp nextEventMatchingMask:NSEventMaskAny untilDate:[NSDate distantPast] inMode:NSDefaultRunLoopMode dequeue:YES])) [NSApp sendEvent:event];
    }
}

int dog_cef_number(void *window) {return (int)[[(__bridge NSView*)window window] windowNumber];}
