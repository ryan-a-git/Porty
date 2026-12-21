#import <QuartzCore/QuartzCore.h>
#import <Cocoa/Cocoa.h>
#import <Carbon/Carbon.h>

static NSStatusItem *item;
static NSWindow *panel;
static EventHotKeyRef shortcut;
static BOOL choosing;
extern void add_folder(const char *);

static CGFloat preferredHeight = 500;
static void layout_panel(NSScreen *screen) {
    if (!screen || !panel) return;
    NSRect area = screen.visibleFrame;
    const CGFloat inset = 8;
    CGFloat width = panel.frame.size.width;
    CGFloat height = MIN(preferredHeight, MAX(1, NSHeight(area) - 2 * inset));
    CGFloat x = MAX(NSMinX(area), NSMaxX(area) - width - inset);
    NSRect target = NSMakeRect(x, NSMaxY(area) - inset - height, width, height);
    if (!NSEqualRects(panel.frame, target)) [panel setFrame:target display:YES];
}

// GPUI measures during paint. Defer AppKit resize callbacks until paint completes.
void porty_height(double height) {
    height = ceil(height);
    if (height == preferredHeight) return;
    preferredHeight = height;
    dispatch_async(dispatch_get_main_queue(), ^{
        if (panel.isVisible) layout_panel(panel.screen);
    });
}

static void toggle(void) {
    if (choosing) return;
    if (panel.isVisible) { [panel orderOut:nil]; return; }
    // Menu items can sit near the center on a crowded menu bar.
    NSScreen *screen = NSScreen.mainScreen;
    NSPoint pointer = NSEvent.mouseLocation;
    for (NSScreen *candidate in NSScreen.screens) {
        if (NSPointInRect(pointer, candidate.frame)) {
            screen = candidate;
            break;
        }
    }
    layout_panel(screen);
    [NSApp activateIgnoringOtherApps:YES];
    [panel makeKeyAndOrderFront:nil];
}

@interface StatusController : NSObject
@end
@implementation StatusController
- (void)pressed:(id)sender { toggle(); }
@end
static StatusController *controller;
static OSStatus pressed(EventHandlerCallRef next, EventRef event, void *data) {
    (void)next; (void)event; (void)data;
    toggle();
    return noErr;
}

static void show_picker(void) {
    choosing = YES;
    NSOpenPanel *picker = NSOpenPanel.openPanel;
    picker.canChooseDirectories = YES;
    picker.canChooseFiles = NO;
    picker.prompt = @"Add project";
    if ([picker runModal] == NSModalResponseOK) add_folder(picker.URL.fileSystemRepresentation);
    choosing = NO;
    [panel makeKeyAndOrderFront:nil];
}

// Menu bar mark: an Ethernet-style port socket, drawn as a template image so it follows the menu bar's tint.
static NSImage *porty_icon(void) {
    NSImage *image = [NSImage imageWithSize:NSMakeSize(18, 18) flipped:YES drawingHandler:^BOOL(NSRect rect) {
        (void)rect;
        [NSColor.blackColor set];
        NSBezierPath *frame = [NSBezierPath bezierPathWithRoundedRect:NSMakeRect(1.75, 2.75, 14.5, 12.5) xRadius:3.5 yRadius:3.5];
        frame.lineWidth = 1.5;
        [frame stroke];
        NSBezierPath *socket = [NSBezierPath bezierPath];
        [socket moveToPoint:NSMakePoint(5, 6)];
        [socket lineToPoint:NSMakePoint(13, 6)];
        [socket lineToPoint:NSMakePoint(13, 10.5)];
        [socket lineToPoint:NSMakePoint(11, 10.5)];
        [socket lineToPoint:NSMakePoint(11, 12.5)];
        [socket lineToPoint:NSMakePoint(7, 12.5)];
        [socket lineToPoint:NSMakePoint(7, 10.5)];
        [socket lineToPoint:NSMakePoint(5, 10.5)];
        [socket closePath];
        [socket fill];
        [NSGraphicsContext.currentContext setCompositingOperation:NSCompositingOperationClear];
        for (int i = 0; i < 3; i++) NSRectFill(NSMakeRect(6.75 + i * 1.75, 6, 1, 2.25));
        return YES;
    }];
    image.template = YES;
    image.accessibilityDescription = @"Porty";
    return image;
}

bool install_status(void *view) {
    panel = ((__bridge NSView *)view).window;
    [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
    panel.level = NSStatusWindowLevel;
    panel.animationBehavior = NSWindowAnimationBehaviorNone;
    panel.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary;
    panel.hasShadow = YES;
    panel.contentView.wantsLayer = YES;
    panel.contentView.layer.cornerRadius = 14;
    panel.contentView.layer.masksToBounds = YES;
    panel.opaque = NO;
    panel.backgroundColor = NSColor.clearColor;
    item = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
    controller = [StatusController new];
    item.button.image = porty_icon();
    item.button.target = controller;
    item.button.action = @selector(pressed:);
    [NSNotificationCenter.defaultCenter addObserverForName:NSWindowDidResignKeyNotification object:panel queue:nil usingBlock:^(NSNotification *n) {
        (void)n;
        if (!choosing) [panel orderOut:nil];
    }];
    [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown handler:^NSEvent *(NSEvent *e) {
        if (!choosing && e.keyCode == kVK_Escape && panel.isKeyWindow) { [panel orderOut:nil]; return nil; }
        return e;
    }];
    [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationDidChangeScreenParametersNotification object:nil queue:nil usingBlock:^(NSNotification *note) {
        (void)note;
        if (panel.isVisible) layout_panel(panel.screen);
    }];
    EventTypeSpec type = { kEventClassKeyboard, kEventHotKeyPressed };
    EventHotKeyID key = { 'DSMG', 1 };
    return InstallApplicationEventHandler(pressed, 1, &type, NULL, NULL) == noErr &&
        RegisterEventHotKey(kVK_ANSI_P, controlKey | optionKey, key, GetApplicationEventTarget(), 0, &shortcut) == noErr;
}

void show_panel(void) {
    dispatch_async(dispatch_get_main_queue(), ^{ if (!panel.isVisible) toggle(); });
}

void select_folder(void) {
    dispatch_async(dispatch_get_main_queue(), ^{ show_picker(); });
}
