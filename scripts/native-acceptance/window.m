// Link only into the test host. macOS 14.4+ can enumerate its own windows
// without asking for screen recording access. Never fall back to the display.
#import <AppKit/AppKit.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <CoreImage/CoreImage.h>

@interface WindowProbe : NSObject <SCStreamOutput, SCStreamDelegate>
@property(strong) SCStream *stream;
@property(strong) CIContext *context;
@property(strong) NSURL *directory;
@property(strong) dispatch_queue_t queue;
@property NSUInteger count;
@property BOOL failed;

@end

@implementation WindowProbe
- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    self.failed = YES;
    NSLog(@"window stream stopped: %@",error);
}
- (void)stream:(SCStream *)stream didOutputSampleBuffer:(CMSampleBufferRef)sample
        ofType:(SCStreamOutputType)kind {
    if (kind != SCStreamOutputTypeScreen || !CMSampleBufferIsValid(sample)) return;
    NSArray *items = (__bridge NSArray *)CMSampleBufferGetSampleAttachmentsArray(sample,NO);
    NSNumber *status = items.firstObject[SCStreamFrameInfoStatus];
    if (!status || status.integerValue != SCFrameStatusComplete) return;
    CVImageBufferRef pixels = CMSampleBufferGetImageBuffer(sample);
    if (!pixels || self.count >= 240) { self.failed = YES; return; }
    double t = CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sample));
    NSString *name = [NSString stringWithFormat:@"%04lu-%.6f.png",(unsigned long)self.count++,t];
    CIImage *image = [CIImage imageWithCVPixelBuffer:pixels];
    NSError *error = nil;
    if (![self.context writePNGRepresentationOfImage:image
       toURL:[self.directory URLByAppendingPathComponent:name] format:kCIFormatRGBA8
       colorSpace:NSColorSpace.sRGBColorSpace.CGColorSpace options:@{} error:&error]) {
        self.failed = YES;
    }
}
@end

// The supplied NSWindow must belong to this host. Call from a worker thread
// before revealing it, never block the AppKit event loop.
void *dog_record(NSWindow *window, const char *folder) {
    if (!window || !folder || NSThread.isMainThread) return NULL;
    __block NSInteger number = -1;
    dispatch_sync(dispatch_get_main_queue(), ^{
        if ([NSApp.windows containsObject:window]) number = window.windowNumber;
    });
    if (number <= 0) return NULL;
    WindowProbe *probe = [WindowProbe new];
    probe.queue = dispatch_queue_create("codes.dog.frames", DISPATCH_QUEUE_SERIAL);
    probe.context = [CIContext contextWithOptions:nil];
    probe.directory = [NSURL fileURLWithPath:@(folder) isDirectory:YES];
    dispatch_semaphore_t ready = dispatch_semaphore_create(0);
    __block BOOL started = NO;
    [SCShareableContent getCurrentProcessShareableContentWithCompletionHandler:^(SCShareableContent *content, NSError *err) {
        for (SCWindow *w in content.windows) {
            if (w.frame.size.width < 100 || w.frame.size.height < 100 || w.windowID != number || w.owningApplication.processID != NSProcessInfo.processInfo.processIdentifier) continue;
            SCContentFilter *filter = [[SCContentFilter alloc] initWithDesktopIndependentWindow:w];
            SCStreamConfiguration *config = [SCStreamConfiguration new];
            config.showsCursor = NO;
            config.capturesAudio = NO;
            config.ignoreShadowsSingleWindow = YES;
            config.minimumFrameInterval = CMTimeMake(1,60);
            config.queueDepth = 6;
            config.width = MIN(960,w.frame.size.width);
            config.height = config.width * w.frame.size.height / w.frame.size.width;
            probe.stream = [[SCStream alloc] initWithFilter:filter configuration:config delegate:probe];
            NSError *error = nil;
            if (![probe.stream addStreamOutput:probe type:SCStreamOutputTypeScreen sampleHandlerQueue:probe.queue error:&error]) break;
            [probe.stream startCaptureWithCompletionHandler:^(NSError *error){
                started = error == nil;
                if (error) NSLog(@"window stream unavailable: %@",error);
                dispatch_semaphore_signal(ready);
            }];
            return;
        }
        NSLog(@"No eligible window %ld (%lu own windows): %@",(long)number,(unsigned long)content.windows.count,err);
        dispatch_semaphore_signal(ready);
    }];
    if (dispatch_semaphore_wait(ready,dispatch_time(DISPATCH_TIME_NOW,5*NSEC_PER_SEC)) || !started) return NULL;
    return (__bridge_retained void *)probe;
}

int dog_stop(void *handle) {
    if (!handle) return -1;
    WindowProbe *probe = (__bridge_transfer WindowProbe *)handle;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    [probe.stream stopCaptureWithCompletionHandler:^(NSError *error){
        if (error) probe.failed = YES;
        dispatch_semaphore_signal(done);
    }];
    if (dispatch_semaphore_wait(done,dispatch_time(DISPATCH_TIME_NOW,5*NSEC_PER_SEC))) return -1;
    dispatch_sync(probe.queue, ^{});
    [probe.stream removeStreamOutput:probe type:SCStreamOutputTypeScreen error:nil];
    return probe.failed ? -1 : (int)probe.count;
}

// Mark the start of the visibility request on the same clock as SCStream.
// Keep pre-show frames on disk so a reviewer can inspect them independently.
void dog_reveal(const char *folder) {
    double host = CMTimeGetSeconds(CMClockGetTime(CMClockGetHostTimeClock()));
    NSString *path = [@(folder) stringByAppendingPathComponent:@"reveal.txt"];
    [[NSString stringWithFormat:@"%.6f",host] writeToFile:path atomically:YES
                   encoding:NSUTF8StringEncoding error:nil];
}
