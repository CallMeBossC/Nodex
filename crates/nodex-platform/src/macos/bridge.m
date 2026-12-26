#import "bridge.h"

#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <CoreFoundation/CoreFoundation.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <Foundation/Foundation.h>
#import <IOKit/pwr_mgt/IOPMLib.h>
#import <IOSurface/IOSurface.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <VideoToolbox/VideoToolbox.h>

#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static const uint8_t kAnnexBStartCode[4] = {0x00, 0x00, 0x00, 0x01};

// ---------------------------------------------------------------------------
// Private CoreGraphics Virtual Display Forward Declarations (runtime lookup)
// ---------------------------------------------------------------------------

@interface CGVirtualDisplayMode : NSObject
- (instancetype)initWithWidth:(unsigned int)width height:(unsigned int)height refreshRate:(double)refreshRate;
@end

@interface CGVirtualDisplaySettings : NSObject
@property (nonatomic, assign) unsigned int hiDPI;
@property (nonatomic, copy) NSArray<CGVirtualDisplayMode *> *modes;
@end

@interface CGVirtualDisplayDescriptor : NSObject
@property (nonatomic, assign) unsigned int vendorID;
@property (nonatomic, assign) unsigned int productID;
@property (nonatomic, assign) unsigned int serialNum;
@property (nonatomic, copy) NSString *name;
@property (nonatomic, assign) unsigned int maxPixelsWide;
@property (nonatomic, assign) unsigned int maxPixelsHigh;
@property (nonatomic, assign) CGSize sizeInMillimeters;
@property (nonatomic, assign) CGPoint redPrimary;
@property (nonatomic, assign) CGPoint greenPrimary;
@property (nonatomic, assign) CGPoint bluePrimary;
@property (nonatomic, assign) CGPoint whitePoint;
@property (nonatomic, strong) dispatch_queue_t queue;
@property (nonatomic, copy) void (^terminationHandler)(id, id);
@end

@interface CGVirtualDisplay : NSObject
@property (nonatomic, readonly) uint32_t displayID;
- (instancetype)initWithDescriptor:(CGVirtualDisplayDescriptor *)descriptor;
- (BOOL)applySettings:(CGVirtualDisplaySettings *)settings;
@end

static pthread_mutex_t g_vdMutex = PTHREAD_MUTEX_INITIALIZER;
static id g_virtualDisplay = nil;
static uint32_t g_virtualDisplayId = 0;
static volatile int32_t g_scPermissionVerified = 0;
static volatile int32_t g_screenPermRequestedOnce = 0;

static void write_cstr(char *buf, size_t buf_len, NSString *msg) {
    if (!buf || buf_len == 0) return;
    if (!msg) {
        buf[0] = '\0';
        return;
    }
    const char *utf8 = [msg UTF8String];
    if (!utf8) {
        buf[0] = '\0';
        return;
    }
    snprintf(buf, buf_len, "%s", utf8);
}

static int is_display_in_active_list(uint32_t target_id) {
    if (target_id == 0) return 0;
    CGDirectDisplayID ids[16];
    uint32_t count = 0;
    if (CGGetActiveDisplayList(16, ids, &count) != kCGErrorSuccess) return 0;
    for (uint32_t i = 0; i < count; i++) {
        if (ids[i] == target_id) return 1;
    }
    return 0;
}

// ---------------------------------------------------------------------------
// Permissions & Displays
// ---------------------------------------------------------------------------

int32_t nodex_macos_has_screen_permission(void) {
    return (CGPreflightScreenCaptureAccess() || g_scPermissionVerified) ? 1 : 0;
}

int32_t nodex_macos_request_screen_permission(void) {
    return CGRequestScreenCaptureAccess() ? 1 : 0;
}

int32_t nodex_macos_has_accessibility_permission(void) {
    return AXIsProcessTrusted() ? 1 : 0;
}

int32_t nodex_macos_request_accessibility_permission(void) {
    @autoreleasepool {
        NSDictionary *opts = @{ (__bridge id)kAXTrustedCheckOptionPrompt: @YES };
        return AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)opts) ? 1 : 0;
    }
}

int32_t nodex_macos_open_settings(int32_t kind) {
    @autoreleasepool {
        // Actively trigger macOS TCC registration so NodeX appears in the Settings list.
        if (kind == 0) {
            CGRequestScreenCaptureAccess();
        } else {
            nodex_macos_request_accessibility_permission();
        }
        NSString *urlStr = (kind == 0)
            ? @"x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
            : @"x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
        NSURL *url = [NSURL URLWithString:urlStr];
        if (!url) return -1;
        return [[NSWorkspace sharedWorkspace] openURL:url] ? 0 : -1;
    }
}

int32_t nodex_macos_list_displays(NodeXDisplayInfo *out, int32_t max_count) {
    if (!out || max_count <= 0) return 0;
    uint32_t cap = (uint32_t)max_count;
    CGDirectDisplayID *ids = (CGDirectDisplayID *)calloc(cap, sizeof(CGDirectDisplayID));
    if (!ids) return 0;
    uint32_t count = 0;
    CGError err = CGGetActiveDisplayList(cap, ids, &count);
    if (err != kCGErrorSuccess) {
        free(ids);
        return 0;
    }
    uint32_t vdId = nodex_macos_virtual_display_id();
    for (uint32_t i = 0; i < count; i++) {
        CGDirectDisplayID did = ids[i];
        CGRect bounds = CGDisplayBounds(did);
        out[i].display_id = did;
        out[i].origin_x = (int32_t)bounds.origin.x;
        out[i].origin_y = (int32_t)bounds.origin.y;
        out[i].logical_width = (uint32_t)bounds.size.width;
        out[i].logical_height = (uint32_t)bounds.size.height;
        out[i].pixel_width = (uint32_t)CGDisplayPixelsWide(did);
        out[i].pixel_height = (uint32_t)CGDisplayPixelsHigh(did);
        CGDisplayModeRef mode = CGDisplayCopyDisplayMode(did);
        if (mode) {
            out[i].pixel_width = (uint32_t)CGDisplayModeGetPixelWidth(mode);
            out[i].pixel_height = (uint32_t)CGDisplayModeGetPixelHeight(mode);
            CGDisplayModeRelease(mode);
        }
        out[i].is_primary = CGDisplayIsMain(did) ? 1 : 0;
        out[i].is_virtual = (vdId != 0 && did == vdId) ? 1 : 0;
    }
    free(ids);
    return (int32_t)count;
}

void nodex_macos_wake_display(void) {
    IOPMAssertionID wakeId = kIOPMNullAssertionID;
    IOReturn rc = IOPMAssertionDeclareUserActivity(
        CFSTR("NodeX remote desktop session"),
        kIOPMUserActiveLocal,
        &wakeId
    );
    if (rc == kIOReturnSuccess && wakeId != kIOPMNullAssertionID) {
        IOPMAssertionRelease(wakeId);
    }
}

uint32_t nodex_macos_virtual_display_id(void) {
    pthread_mutex_lock(&g_vdMutex);
    uint32_t id = g_virtualDisplayId;
    if (id != 0 && !is_display_in_active_list(id)) {
        // Still keep reference briefly while WindowServer finishes registering? Only clear if nil.
        if (!g_virtualDisplay) {
            id = 0;
            g_virtualDisplayId = 0;
        }
    }
    pthread_mutex_unlock(&g_vdMutex);
    return (id != 0 && is_display_in_active_list(id)) ? id : 0;
}

int32_t nodex_macos_has_physical_display(void) {
    pthread_mutex_lock(&g_vdMutex);
    uint32_t vdId = g_virtualDisplayId;
    pthread_mutex_unlock(&g_vdMutex);

    CGDirectDisplayID ids[16];
    uint32_t count = 0;
    if (CGGetActiveDisplayList(16, ids, &count) != kCGErrorSuccess) {
        return 0;
    }
    for (uint32_t i = 0; i < count; i++) {
        CGDirectDisplayID did = ids[i];
        if (vdId != 0 && did == vdId) continue;
        if (!CGDisplayIsOnline(did) || CGDisplayIsAsleep(did)) continue;
        CGRect bounds = CGDisplayBounds(did);
        if (bounds.size.width < 320.0 || bounds.size.height < 240.0) continue;
        if (CGDisplayIsBuiltin(did)) return 1;
        CGSize mm = CGDisplayScreenSize(did);
        if (mm.width >= 10.0 && mm.height >= 10.0) return 1;
    }
    return 0;
}

uint32_t nodex_macos_ensure_virtual_display(uint32_t width, uint32_t height, uint32_t fps) {
    @autoreleasepool {
        uint32_t targetW = (width > 0) ? width : 1920;
        uint32_t targetH = (height > 0) ? height : 1080;
        uint32_t targetFps = (fps > 0) ? fps : 60;

        pthread_mutex_lock(&g_vdMutex);
        if (g_virtualDisplay && g_virtualDisplayId != 0 && is_display_in_active_list(g_virtualDisplayId)) {
            uint32_t existing = g_virtualDisplayId;
            pthread_mutex_unlock(&g_vdMutex);
            nodex_macos_wake_display();
            return existing;
        }

        Class vdClass = NSClassFromString(@"CGVirtualDisplay");
        Class descClass = NSClassFromString(@"CGVirtualDisplayDescriptor");
        Class settingsClass = NSClassFromString(@"CGVirtualDisplaySettings");
        Class modeClass = NSClassFromString(@"CGVirtualDisplayMode");
        if (!vdClass || !descClass || !settingsClass || !modeClass) {
            pthread_mutex_unlock(&g_vdMutex);
            return 0;
        }

        CGVirtualDisplayDescriptor *desc = [[descClass alloc] init];
        desc.name = @"NodeX Virtual Display";
        desc.vendorID = 0x1E6D;
        desc.productID = 0x5B11;
        desc.serialNum = 0x0001;
        desc.maxPixelsWide = targetW;
        desc.maxPixelsHigh = targetH;
        desc.sizeInMillimeters = CGSizeMake(531.0, 299.0);
        desc.redPrimary = CGPointMake(0.64, 0.33);
        desc.greenPrimary = CGPointMake(0.30, 0.60);
        desc.bluePrimary = CGPointMake(0.15, 0.06);
        desc.whitePoint = CGPointMake(0.3127, 0.3290);
        desc.queue = dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0);
        desc.terminationHandler = ^(id disp, id info) {
            (void)disp;
            (void)info;
        };

        CGVirtualDisplay *vd = [[vdClass alloc] initWithDescriptor:desc];
        if (!vd) {
            pthread_mutex_unlock(&g_vdMutex);
            return 0;
        }

        CGVirtualDisplayMode *primaryMode = [[modeClass alloc] initWithWidth:targetW height:targetH refreshRate:(double)targetFps];
        CGVirtualDisplayMode *fallbackMode = [[modeClass alloc] initWithWidth:1280 height:720 refreshRate:60.0];
        CGVirtualDisplaySettings *settings = [[settingsClass alloc] init];
        settings.hiDPI = 0;
        settings.modes = @[primaryMode, fallbackMode];
        if (![vd applySettings:settings]) {
            pthread_mutex_unlock(&g_vdMutex);
            return 0;
        }

        uint32_t newId = vd.displayID;
        g_virtualDisplay = vd;
        g_virtualDisplayId = newId;
        pthread_mutex_unlock(&g_vdMutex);

        for (int attempt = 0; attempt < 15; attempt++) {
            if (is_display_in_active_list(newId)) break;
            usleep(100 * 1000);
        }
        nodex_macos_wake_display();
        return newId;
    }
}

void nodex_macos_destroy_virtual_display(void) {
    @autoreleasepool {
        pthread_mutex_lock(&g_vdMutex);
        g_virtualDisplay = nil;
        g_virtualDisplayId = 0;
        pthread_mutex_unlock(&g_vdMutex);
    }
}

void nodex_macos_lock_screen(void) {
    @autoreleasepool {
        // Trigger macOS display sleep / lock immediately via pmset without private symbols.
        NSTask *task = [[NSTask alloc] init];
        task.launchPath = @"/usr/bin/pmset";
        task.arguments = @[@"displaysleepnow"];
        @try {
            [task launch];
        } @catch (NSException *exception) {
            (void)exception;
        }
    }
}

int32_t nodex_macos_is_screen_locked(void) {
    CFDictionaryRef dict = CGSessionCopyCurrentDictionary();
    if (!dict) return 0;
    CFBooleanRef locked = (CFBooleanRef)CFDictionaryGetValue(dict, CFSTR("CGSSessionScreenIsLocked"));
    int32_t res = 0;
    if (locked && CFGetTypeID(locked) == CFBooleanGetTypeID() && CFBooleanGetValue(locked)) {
        res = 1;
    }
    CFRelease(dict);
    return res;
}

int64_t nodex_macos_clipboard_change_count(void) {
    @autoreleasepool {
        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        return pb ? (int64_t)[pb changeCount] : -1;
    }
}

// ---------------------------------------------------------------------------
// ScreenCaptureKit Capturer
// ---------------------------------------------------------------------------

@interface NodeXStreamOutput : NSObject <SCStreamOutput, SCStreamDelegate>
@property (nonatomic, assign) NodeXFrameCallback callback;
@property (nonatomic, assign) void *userData;
@property (atomic, assign) BOOL stopped;
@property (atomic, copy) NSString *stopError;
@end

@implementation NodeXStreamOutput

- (void)stream:(SCStream *)stream
didOutputSampleBuffer:(CMSampleBufferRef)sampleBuffer
        ofType:(SCStreamOutputType)type {
    if (self.stopped || type != SCStreamOutputTypeScreen || !sampleBuffer) return;
    if (!CMSampleBufferDataIsReady(sampleBuffer)) return;

    // Skip idle/blank/suspended empty callbacks from ScreenCaptureKit.
    CFArrayRef attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, false);
    if (attachments && CFArrayGetCount(attachments) > 0) {
        CFDictionaryRef dict = (CFDictionaryRef)CFArrayGetValueAtIndex(attachments, 0);
        if (dict) {
            CFNumberRef statusNum = (CFNumberRef)CFDictionaryGetValue(dict, (__bridge CFStringRef)SCStreamFrameInfoStatus);
            if (statusNum) {
                NSInteger statusVal = 0;
                CFNumberGetValue(statusNum, kCFNumberNSIntegerType, &statusVal);
                if (statusVal != SCFrameStatusComplete && statusVal != SCFrameStatusStarted) {
                    return;
                }
            }
        }
    }

    CVImageBufferRef imageBuffer = CMSampleBufferGetImageBuffer(sampleBuffer);
    if (!imageBuffer) return;

    if (CVPixelBufferLockBaseAddress(imageBuffer, kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess) {
        return;
    }

    size_t width = CVPixelBufferGetWidth(imageBuffer);
    size_t height = CVPixelBufferGetHeight(imageBuffer);
    size_t srcStride = CVPixelBufferGetBytesPerRow(imageBuffer);
    uint8_t *srcBase = (uint8_t *)CVPixelBufferGetBaseAddress(imageBuffer);

    if (srcBase && width > 0 && height > 0 && self.callback) {
        size_t dstStride = width * 4;
        uint8_t *tight = NULL;
        const uint8_t *deliverPtr = srcBase;
        if (srcStride != dstStride) {
            tight = (uint8_t *)malloc(dstStride * height);
            if (tight) {
                for (size_t row = 0; row < height; row++) {
                    memcpy(tight + row * dstStride, srcBase + row * srcStride, dstStride);
                }
                deliverPtr = tight;
            } else {
                CVPixelBufferUnlockBaseAddress(imageBuffer, kCVPixelBufferLock_ReadOnly);
                return;
            }
        }
        CMTime pts = CMSampleBufferGetPresentationTimeStamp(sampleBuffer);
        uint64_t pts_us = 0;
        if (CMTIME_IS_VALID(pts)) {
            double sec = CMTimeGetSeconds(pts);
            if (sec > 0.0) pts_us = (uint64_t)(sec * 1000000.0);
        }
        self.callback(self.userData, deliverPtr, (uint32_t)width, (uint32_t)height, pts_us);
        if (tight) free(tight);
    }

    CVPixelBufferUnlockBaseAddress(imageBuffer, kCVPixelBufferLock_ReadOnly);
}

- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    (void)stream;
    NSString *msg = error
        ? [NSString stringWithFormat:@"SCStream 已停止 (%@ %ld): %@", error.domain, (long)error.code, error.localizedDescription]
        : @"SCStream 已停止";
    NSLog(@"[NodeX] %@", msg);
    self.stopError = msg;
    self.stopped = YES;
}

@end

@interface NodeXCaptureHandle : NSObject
@property (nonatomic, strong) SCStream *stream;
@property (nonatomic, strong) NodeXStreamOutput *output;
@property (nonatomic, strong) dispatch_queue_t queue;
@property (nonatomic, assign) IOPMAssertionID sleepAssertion;
@end

@implementation NodeXCaptureHandle
@end

static int is_sc_permission_denied_error(NSError *error) {
    if (!error) return 0;
    if (error.code == -3801) return 1;
    if ([error.domain isEqualToString:SCStreamErrorDomain] && error.code == SCStreamErrorUserDeclined) {
        return 1;
    }
    return 0;
}

static NSString *format_permission_denied_msg(NSError *error) {
    return [NSString stringWithFormat:
        @"macOS 未授权屏幕录制权限 (SCStreamError %ld)。请在「系统设置 → 隐私与安全性 → 屏幕录制」中勾选 NodeX（若更新重装后已勾选仍报错，请先选中点「-」移除再重新添加），然后完全退出(⌘Q)并重启 NodeX。",
        (long)(error ? error.code : -3801)];
}

static NodeXCaptureHandle *nodex_sc_start_once(
    uint32_t display_id,
    uint32_t width,
    uint32_t height,
    uint32_t fps,
    int32_t show_cursor,
    NodeXFrameCallback cb,
    void *user_data,
    int32_t *out_no_displays,
    int32_t *out_perm_denied,
    char *err_buf,
    size_t err_buf_len
) {
    if (out_no_displays) *out_no_displays = 0;
    if (out_perm_denied) *out_perm_denied = 0;

    // Phase 1: Query shareable content on its own semaphore. Never touch caller stack C pointers inside async blocks.
    dispatch_semaphore_t contentSem = dispatch_semaphore_create(0);
    __block SCShareableContent *capturedContent = nil;
    __block NSError *contentErr = nil;

    [SCShareableContent getShareableContentExcludingDesktopWindows:NO
                                              onScreenWindowsOnly:YES
                                                completionHandler:^(SCShareableContent *content, NSError *error) {
        capturedContent = content;
        contentErr = error;
        dispatch_semaphore_signal(contentSem);
    }];

    long contentWait = dispatch_semaphore_wait(contentSem, dispatch_time(DISPATCH_TIME_NOW, 8 * NSEC_PER_SEC));
    if (contentWait != 0) {
        NSString *msg = @"ScreenCaptureKit 获取屏幕列表超时 (8s)";
        NSLog(@"[NodeX] %@", msg);
        write_cstr(err_buf, err_buf_len, msg);
        return nil;
    }

    if (contentErr) {
        if (is_sc_permission_denied_error(contentErr)) {
            g_scPermissionVerified = 0;
            if (out_perm_denied) *out_perm_denied = 1;
            if (!g_screenPermRequestedOnce) {
                g_screenPermRequestedOnce = 1;
                CGRequestScreenCaptureAccess();
            }
            NSString *msg = format_permission_denied_msg(contentErr);
            NSLog(@"[NodeX] %@", msg);
            write_cstr(err_buf, err_buf_len, msg);
        } else {
            NSString *msg = [NSString stringWithFormat:@"ScreenCaptureKit 获取屏幕失败 (%@ %ld): %@",
                             contentErr.domain, (long)contentErr.code, contentErr.localizedDescription];
            NSLog(@"[NodeX] %@", msg);
            write_cstr(err_buf, err_buf_len, msg);
        }
        return nil;
    }

    if (!capturedContent || capturedContent.displays.count == 0) {
        if (out_no_displays) *out_no_displays = 1;
        NSString *msg = @"未检测到可用显示器 (SCShareableContent displays=0)";
        NSLog(@"[NodeX] %@", msg);
        write_cstr(err_buf, err_buf_len, msg);
        return nil;
    }

    g_scPermissionVerified = 1;

    // Phase 2: Build and start SCStream OUTSIDE getShareableContent completion handler to avoid serial queue deadlock.
    SCDisplay *target = nil;
    for (SCDisplay *d in capturedContent.displays) {
        if (d.displayID == display_id) {
            target = d;
            break;
        }
    }
    if (!target) target = capturedContent.displays.firstObject;

    SCContentFilter *filter = [[SCContentFilter alloc] initWithDisplay:target excludingWindows:@[]];
    SCStreamConfiguration *cfg = [[SCStreamConfiguration alloc] init];

    double srcW = (double)(target.width > 0 ? target.width : 1920);
    double srcH = (double)(target.height > 0 ? target.height : 1080);
    CGDisplayModeRef mode = CGDisplayCopyDisplayMode(target.displayID);
    if (mode) {
        size_t pw = CGDisplayModeGetPixelWidth(mode);
        size_t ph = CGDisplayModeGetPixelHeight(mode);
        if (pw > 0 && ph > 0) {
            srcW = (double)pw;
            srcH = (double)ph;
        }
        CGDisplayModeRelease(mode);
    }

    double maxW = (width > 0) ? (double)width : srcW;
    double maxH = (height > 0) ? (double)height : srcH;
    double scale = 1.0;
    if (srcW > maxW || srcH > maxH) {
        double sx = maxW / srcW;
        double sy = maxH / srcH;
        scale = (sx < sy) ? sx : sy;
    }
    uint32_t outW = (uint32_t)(srcW * scale + 0.5);
    uint32_t outH = (uint32_t)(srcH * scale + 0.5);
    // Align width to a multiple of 8 so OpenH264 uses its AVX2/wide SIMD path on Windows/Linux.
    outW &= ~7u;
    outH &= ~1u;
    if (outW < 16) outW = 16;
    if (outH < 16) outH = 16;

    cfg.width = outW;
    cfg.height = outH;
    cfg.pixelFormat = kCVPixelFormatType_32BGRA;
    cfg.minimumFrameInterval = CMTimeMake(1, (int32_t)(fps > 0 ? fps : 60));
    cfg.queueDepth = 2;
    cfg.showsCursor = show_cursor ? YES : NO;

    NodeXStreamOutput *output = [[NodeXStreamOutput alloc] init];
    output.callback = cb;
    output.userData = user_data;
    output.stopped = NO;
    output.stopError = nil;

    dispatch_queue_t q = dispatch_queue_create("com.nodex.screencapture", DISPATCH_QUEUE_SERIAL);
    SCStream *stream = [[SCStream alloc] initWithFilter:filter configuration:cfg delegate:output];
    NSError *addErr = nil;
    if (![stream addStreamOutput:output type:SCStreamOutputTypeScreen sampleHandlerQueue:q error:&addErr] || addErr) {
        NSString *msg = addErr
            ? [NSString stringWithFormat:@"ScreenCaptureKit 添加输出失败 (%@ %ld): %@", addErr.domain, (long)addErr.code, addErr.localizedDescription]
            : @"ScreenCaptureKit 添加输出失败";
        NSLog(@"[NodeX] %@", msg);
        write_cstr(err_buf, err_buf_len, msg);
        return nil;
    }

    dispatch_semaphore_t startSem = dispatch_semaphore_create(0);
    __block NSError *startErr = nil;
    __block BOOL startDone = NO;
    [stream startCaptureWithCompletionHandler:^(NSError *err) {
        startErr = err;
        startDone = YES;
        dispatch_semaphore_signal(startSem);
    }];

    long startWait = dispatch_semaphore_wait(startSem, dispatch_time(DISPATCH_TIME_NOW, 6 * NSEC_PER_SEC));
    if (startWait != 0 || !startDone) {
        NSString *msg = @"ScreenCaptureKit 启动采集超时 (6s)";
        NSLog(@"[NodeX] %@", msg);
        write_cstr(err_buf, err_buf_len, msg);
        return nil;
    }

    if (startErr) {
        if (is_sc_permission_denied_error(startErr)) {
            g_scPermissionVerified = 0;
            if (out_perm_denied) *out_perm_denied = 1;
            NSString *msg = format_permission_denied_msg(startErr);
            NSLog(@"[NodeX] %@", msg);
            write_cstr(err_buf, err_buf_len, msg);
        } else {
            NSString *msg = [NSString stringWithFormat:@"ScreenCaptureKit 启动采集失败 (%@ %ld): %@",
                             startErr.domain, (long)startErr.code, startErr.localizedDescription];
            NSLog(@"[NodeX] %@", msg);
            write_cstr(err_buf, err_buf_len, msg);
        }
        return nil;
    }

    NodeXCaptureHandle *h = [[NodeXCaptureHandle alloc] init];
    h.stream = stream;
    h.output = output;
    h.queue = q;
    IOPMAssertionID assertId = kIOPMNullAssertionID;
    if (IOPMAssertionCreateWithName(
            kIOPMAssertionTypePreventUserIdleDisplaySleep,
            kIOPMAssertionLevelOn,
            CFSTR("NodeX Screen Capture Active"),
            &assertId
        ) == kIOReturnSuccess) {
        h.sleepAssertion = assertId;
    } else {
        h.sleepAssertion = kIOPMNullAssertionID;
    }
    return h;
}

void *nodex_sc_start(
    uint32_t display_id,
    uint32_t width,
    uint32_t height,
    uint32_t fps,
    int32_t show_cursor,
    NodeXFrameCallback cb,
    void *user_data,
    char *err_buf,
    size_t err_buf_len
) {
    @autoreleasepool {
        if (err_buf && err_buf_len > 0) err_buf[0] = '\0';
        nodex_macos_wake_display();

        if (!nodex_macos_has_physical_display()) {
            uint32_t vd = nodex_macos_ensure_virtual_display(1920, 1080, 60);
            if (vd != 0 && (display_id == 0 || !is_display_in_active_list(display_id))) {
                display_id = vd;
            }
        }

        int32_t noDisplays = 0;
        int32_t permDenied = 0;
        NodeXCaptureHandle *resultHandle = nodex_sc_start_once(
            display_id, width, height, fps, show_cursor, cb, user_data,
            &noDisplays, &permDenied, err_buf, err_buf_len
        );
        if (!resultHandle && !permDenied && (noDisplays || !nodex_macos_has_physical_display())) {
            uint32_t vd = nodex_macos_ensure_virtual_display(1920, 1080, 60);
            if (vd != 0) {
                for (int attempt = 0; attempt < 3; attempt++) {
                    usleep(300 * 1000);
                    resultHandle = nodex_sc_start_once(
                        vd, width, height, fps, show_cursor, cb, user_data,
                        &noDisplays, &permDenied, err_buf, err_buf_len
                    );
                    if (resultHandle || permDenied) break;
                }
            }
        }
        if (!resultHandle) {
            if (err_buf && err_buf_len > 0 && err_buf[0] == '\0') {
                write_cstr(err_buf, err_buf_len, @"ScreenCaptureKit 启动失败（未知原因）");
            }
            NSLog(@"[NodeX] nodex_sc_start failed: %s", (err_buf && err_buf_len > 0) ? err_buf : "(no details)");
            return NULL;
        }
        return (void *)CFBridgingRetain(resultHandle);
    }
}

int32_t nodex_sc_is_stopped(void *handle, char *err_buf, size_t err_buf_len) {
    if (!handle) return 1;
    @autoreleasepool {
        NodeXCaptureHandle *h = (__bridge NodeXCaptureHandle *)handle;
        if (h.output.stopped) {
            NSString *msg = h.output.stopError ?: @"ScreenCaptureKit 采集流已停止";
            write_cstr(err_buf, err_buf_len, msg);
            return 1;
        }
        return 0;
    }
}

void nodex_sc_stop(void *handle) {
    if (!handle) return;
    @autoreleasepool {
        NodeXCaptureHandle *h = (NodeXCaptureHandle *)CFBridgingRelease(handle);
        h.output.stopped = YES;
        dispatch_semaphore_t sem = dispatch_semaphore_create(0);
        [h.stream stopCaptureWithCompletionHandler:^(NSError *error) {
            (void)error;
            dispatch_semaphore_signal(sem);
        }];
        dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC));
        if (h.sleepAssertion != kIOPMNullAssertionID) {
            IOPMAssertionRelease(h.sleepAssertion);
            h.sleepAssertion = kIOPMNullAssertionID;
        }
    }
}

// ---------------------------------------------------------------------------
// VideoToolbox Hardware Encoder
// ---------------------------------------------------------------------------

typedef struct {
    VTCompressionSessionRef session;
    int32_t codec_type; // 1 = H.264, 2 = HEVC
    uint32_t width;
    uint32_t height;
    NodeXEncodedCallback cb;
    void *user_data;
} NodeXVTEncoder;

static void append_bytes(uint8_t **buf, size_t *len, size_t *cap, const uint8_t *src, size_t n) {
    if (*len + n > *cap) {
        size_t new_cap = (*cap == 0) ? 65536 : *cap;
        while (new_cap < *len + n) new_cap *= 2;
        uint8_t *next = (uint8_t *)realloc(*buf, new_cap);
        if (!next) return;
        *buf = next;
        *cap = new_cap;
    }
    memcpy(*buf + *len, src, n);
    *len += n;
}

static void vt_encoder_output_callback(
    void *outputCallbackRefCon,
    void *sourceFrameRefCon,
    OSStatus status,
    VTEncodeInfoFlags infoFlags,
    CMSampleBufferRef sampleBuffer
) {
    (void)sourceFrameRefCon;
    (void)infoFlags;
    if (status != noErr || !sampleBuffer || !outputCallbackRefCon) return;
    if (!CMSampleBufferDataIsReady(sampleBuffer)) return;

    NodeXVTEncoder *enc = (NodeXVTEncoder *)outputCallbackRefCon;
    if (!enc->cb) return;

    // Detect keyframe
    int32_t is_keyframe = 1;
    CFArrayRef attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, false);
    if (attachments && CFArrayGetCount(attachments) > 0) {
        CFDictionaryRef dict = (CFDictionaryRef)CFArrayGetValueAtIndex(attachments, 0);
        if (dict) {
            CFBooleanRef notSync = (CFBooleanRef)CFDictionaryGetValue(dict, kCMSampleAttachmentKey_NotSync);
            if (notSync && CFBooleanGetValue(notSync)) {
                is_keyframe = 0;
            }
        }
    }

    uint8_t *out_buf = NULL;
    size_t out_len = 0;
    size_t out_cap = 0;

    // Prepend VPS/SPS/PPS on keyframes
    if (is_keyframe) {
        CMFormatDescriptionRef fmt = CMSampleBufferGetFormatDescription(sampleBuffer);
        if (fmt) {
            if (enc->codec_type == 1) {
                size_t paramCount = 0;
                int nalUnitHeaderLen = 0;
                if (CMVideoFormatDescriptionGetH264ParameterSetAtIndex(fmt, 0, NULL, NULL, &paramCount, &nalUnitHeaderLen) == noErr) {
                    for (size_t i = 0; i < paramCount; i++) {
                        const uint8_t *ptr = NULL;
                        size_t sz = 0;
                        if (CMVideoFormatDescriptionGetH264ParameterSetAtIndex(fmt, i, &ptr, &sz, NULL, NULL) == noErr && ptr && sz > 0) {
                            append_bytes(&out_buf, &out_len, &out_cap, kAnnexBStartCode, 4);
                            append_bytes(&out_buf, &out_len, &out_cap, ptr, sz);
                        }
                    }
                }
            } else {
                size_t paramCount = 0;
                int nalUnitHeaderLen = 0;
                if (CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(fmt, 0, NULL, NULL, &paramCount, &nalUnitHeaderLen) == noErr) {
                    for (size_t i = 0; i < paramCount; i++) {
                        const uint8_t *ptr = NULL;
                        size_t sz = 0;
                        if (CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(fmt, i, &ptr, &sz, NULL, NULL) == noErr && ptr && sz > 0) {
                            append_bytes(&out_buf, &out_len, &out_cap, kAnnexBStartCode, 4);
                            append_bytes(&out_buf, &out_len, &out_cap, ptr, sz);
                        }
                    }
                }
            }
        }
    }

    // Convert 4-byte length-prefixed AVCC/HVCC NALUs to Annex-B
    CMBlockBufferRef block = CMSampleBufferGetDataBuffer(sampleBuffer);
    if (block) {
        size_t totalLen = 0;
        char *dataPtr = NULL;
        if (CMBlockBufferGetDataPointer(block, 0, NULL, &totalLen, &dataPtr) == noErr && dataPtr) {
            size_t offset = 0;
            while (offset + 4 <= totalLen) {
                uint32_t naluLen =
                    ((uint32_t)(uint8_t)dataPtr[offset] << 24) |
                    ((uint32_t)(uint8_t)dataPtr[offset + 1] << 16) |
                    ((uint32_t)(uint8_t)dataPtr[offset + 2] << 8) |
                    ((uint32_t)(uint8_t)dataPtr[offset + 3]);
                offset += 4;
                if (naluLen == 0 || offset + naluLen > totalLen) break;
                append_bytes(&out_buf, &out_len, &out_cap, kAnnexBStartCode, 4);
                append_bytes(&out_buf, &out_len, &out_cap, (const uint8_t *)(dataPtr + offset), naluLen);
                offset += naluLen;
            }
        }
    }

    if (out_buf && out_len > 0) {
        CMTime pts = CMSampleBufferGetPresentationTimeStamp(sampleBuffer);
        uint64_t pts_us = 0;
        if (CMTIME_IS_VALID(pts)) {
            double sec = CMTimeGetSeconds(pts);
            if (sec > 0.0) pts_us = (uint64_t)(sec * 1000000.0);
        }
        enc->cb(enc->user_data, out_buf, out_len, pts_us, is_keyframe);
    }
    if (out_buf) free(out_buf);
}

static void set_vt_data_rate_limits(VTCompressionSessionRef session, int32_t bitrate_bps) {
    if (!session || bitrate_bps <= 0) return;
    int64_t peakBytesPerSec = ((int64_t)bitrate_bps / 8) * 3 / 2;
    if (peakBytesPerSec < 500000) peakBytesPerSec = 500000;
    NSArray *limits = @[ @(peakBytesPerSec), @(1.0) ];
    VTSessionSetProperty(session, kVTCompressionPropertyKey_DataRateLimits, (__bridge CFArrayRef)limits);
}

void *nodex_vt_enc_create(
    uint32_t width,
    uint32_t height,
    int32_t codec_type,
    uint32_t fps,
    uint32_t bitrate_bps,
    int32_t chroma_444,
    NodeXEncodedCallback cb,
    void *user_data
) {
    if (width == 0 || height == 0 || !cb) return NULL;
    NodeXVTEncoder *enc = (NodeXVTEncoder *)calloc(1, sizeof(NodeXVTEncoder));
    if (!enc) return NULL;
    enc->codec_type = (codec_type == 1) ? 1 : 2;
    enc->width = width;
    enc->height = height;
    enc->cb = cb;
    enc->user_data = user_data;

    CMVideoCodecType vtCodec = (enc->codec_type == 1) ? kCMVideoCodecType_H264 : kCMVideoCodecType_HEVC;

    NSDictionary *encSpec = @{
        (__bridge NSString *)kVTVideoEncoderSpecification_EnableLowLatencyRateControl: @YES,
    };
    NSDictionary *srcAttrs = @{
        (__bridge NSString *)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA),
        (__bridge NSString *)kCVPixelBufferWidthKey: @(width),
        (__bridge NSString *)kCVPixelBufferHeightKey: @(height),
        (__bridge NSString *)kCVPixelBufferIOSurfacePropertiesKey: @{},
    };

    OSStatus status = VTCompressionSessionCreate(
        kCFAllocatorDefault,
        (int32_t)width,
        (int32_t)height,
        vtCodec,
        (__bridge CFDictionaryRef)encSpec,
        (__bridge CFDictionaryRef)srcAttrs,
        kCFAllocatorDefault,
        vt_encoder_output_callback,
        enc,
        &enc->session
    );
    if (status != noErr || !enc->session) {
        // Retry without EnableLowLatencyRateControl if unsupported on a specific profile/GPU
        status = VTCompressionSessionCreate(
            kCFAllocatorDefault,
            (int32_t)width,
            (int32_t)height,
            vtCodec,
            NULL,
            (__bridge CFDictionaryRef)srcAttrs,
            kCFAllocatorDefault,
            vt_encoder_output_callback,
            enc,
            &enc->session
        );
        if (status != noErr || !enc->session) {
            free(enc);
            return NULL;
        }
    }

    VTSessionSetProperty(enc->session, kVTCompressionPropertyKey_RealTime, kCFBooleanTrue);
    VTSessionSetProperty(enc->session, kVTCompressionPropertyKey_AllowFrameReordering, kCFBooleanFalse);
    VTSessionSetProperty(enc->session, kVTCompressionPropertyKey_PrioritizeEncodingSpeedOverQuality, kCFBooleanTrue);

    int32_t fpsVal = (int32_t)(fps > 0 ? fps : 60);
    CFNumberRef fpsNum = CFNumberCreate(kCFAllocatorDefault, kCFNumberSInt32Type, &fpsVal);
    if (fpsNum) {
        VTSessionSetProperty(enc->session, kVTCompressionPropertyKey_ExpectedFrameRate, fpsNum);
        CFRelease(fpsNum);
    }

    int32_t gop = fpsVal * 5;
    CFNumberRef gopNum = CFNumberCreate(kCFAllocatorDefault, kCFNumberSInt32Type, &gop);
    if (gopNum) {
        VTSessionSetProperty(enc->session, kVTCompressionPropertyKey_MaxKeyFrameInterval, gopNum);
        CFRelease(gopNum);
    }

    int32_t br = (int32_t)(bitrate_bps > 0 ? bitrate_bps : 16000000);
    CFNumberRef brNum = CFNumberCreate(kCFAllocatorDefault, kCFNumberSInt32Type, &br);
    if (brNum) {
        VTSessionSetProperty(enc->session, kVTCompressionPropertyKey_AverageBitRate, brNum);
        CFRelease(brNum);
    }
    set_vt_data_rate_limits(enc->session, br);

    if (enc->codec_type == 1) {
        // Use Constrained Baseline + CAVLC for universal compatibility with OpenH264 on Windows/Linux.
        OSStatus profileSt = VTSessionSetProperty(
            enc->session,
            kVTCompressionPropertyKey_ProfileLevel,
            kVTProfileLevel_H264_ConstrainedBaseline_AutoLevel
        );
        if (profileSt != noErr) {
            VTSessionSetProperty(
                enc->session,
                kVTCompressionPropertyKey_ProfileLevel,
                kVTProfileLevel_H264_Baseline_AutoLevel
            );
        }
        VTSessionSetProperty(
            enc->session,
            kVTCompressionPropertyKey_H264EntropyMode,
            kVTH264EntropyMode_CAVLC
        );
    } else if (chroma_444) {
        VTSessionSetProperty(enc->session, kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_HEVC_Main_AutoLevel);
    } else {
        VTSessionSetProperty(enc->session, kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_HEVC_Main_AutoLevel);
    }

    VTCompressionSessionPrepareToEncodeFrames(enc->session);
    return enc;
}

int32_t nodex_vt_enc_encode(
    void *handle,
    const uint8_t *bgra,
    uint32_t width,
    uint32_t height,
    uint32_t stride,
    uint64_t pts_us,
    int32_t force_keyframe
) {
    if (!handle || !bgra || width == 0 || height == 0) return -1;
    NodeXVTEncoder *enc = (NodeXVTEncoder *)handle;
    if (!enc->session) return -1;

    CVPixelBufferPoolRef pool = VTCompressionSessionGetPixelBufferPool(enc->session);
    CVPixelBufferRef px = NULL;
    CVReturn cvr = kCVReturnError;
    if (pool) {
        cvr = CVPixelBufferPoolCreatePixelBuffer(kCFAllocatorDefault, pool, &px);
    }
    if (cvr != kCVReturnSuccess || !px) {
        NSDictionary *attrs = @{
            (__bridge NSString *)kCVPixelBufferIOSurfacePropertiesKey: @{},
        };
        cvr = CVPixelBufferCreate(
            kCFAllocatorDefault,
            width,
            height,
            kCVPixelFormatType_32BGRA,
            (__bridge CFDictionaryRef)attrs,
            &px
        );
        if (cvr != kCVReturnSuccess || !px) return -2;
    }

    if (CVPixelBufferLockBaseAddress(px, 0) != kCVReturnSuccess) {
        CVPixelBufferRelease(px);
        return -3;
    }

    uint8_t *dstBase = (uint8_t *)CVPixelBufferGetBaseAddress(px);
    size_t dstStride = CVPixelBufferGetBytesPerRow(px);
    size_t copyRow = (size_t)width * 4;
    if (copyRow > dstStride) copyRow = dstStride;
    if (copyRow > stride) copyRow = stride;

    for (uint32_t y = 0; y < height; y++) {
        memcpy(dstBase + y * dstStride, bgra + (size_t)y * stride, copyRow);
    }
    CVPixelBufferUnlockBaseAddress(px, 0);

    CMTime pts = CMTimeMake((int64_t)pts_us, 1000000);
    NSDictionary *frameProps = nil;
    if (force_keyframe) {
        frameProps = @{ (__bridge NSString *)kVTEncodeFrameOptionKey_ForceKeyFrame: @YES };
    }

    VTEncodeInfoFlags infoFlags = 0;
    OSStatus status = VTCompressionSessionEncodeFrame(
        enc->session,
        px,
        pts,
        kCMTimeInvalid,
        (__bridge CFDictionaryRef)frameProps,
        NULL,
        &infoFlags
    );
    CVPixelBufferRelease(px);
    if (status != noErr) return (int32_t)status;

    // Flush this frame synchronously for minimal end-to-end latency.
    VTCompressionSessionCompleteFrames(enc->session, pts);
    return 0;
}

int32_t nodex_vt_enc_set_bitrate(void *handle, uint32_t bitrate_bps) {
    if (!handle) return -1;
    NodeXVTEncoder *enc = (NodeXVTEncoder *)handle;
    if (!enc->session) return -1;
    int32_t br = (int32_t)bitrate_bps;
    CFNumberRef brNum = CFNumberCreate(kCFAllocatorDefault, kCFNumberSInt32Type, &br);
    if (!brNum) return -1;
    OSStatus st = VTSessionSetProperty(enc->session, kVTCompressionPropertyKey_AverageBitRate, brNum);
    CFRelease(brNum);
    set_vt_data_rate_limits(enc->session, br);
    return (int32_t)st;
}

void nodex_vt_enc_destroy(void *handle) {
    if (!handle) return;
    NodeXVTEncoder *enc = (NodeXVTEncoder *)handle;
    if (enc->session) {
        VTCompressionSessionCompleteFrames(enc->session, kCMTimeInvalid);
        VTCompressionSessionInvalidate(enc->session);
        CFRelease(enc->session);
        enc->session = NULL;
    }
    free(enc);
}

// ---------------------------------------------------------------------------
// VideoToolbox Hardware Decoder
// ---------------------------------------------------------------------------

typedef struct {
    VTDecompressionSessionRef session;
    CMVideoFormatDescriptionRef format_desc;
    int32_t codec_type; // 1 = H.264, 2 = HEVC
    uint8_t *vps;
    size_t vps_len;
    uint8_t *sps;
    size_t sps_len;
    uint8_t *pps;
    size_t pps_len;
    int32_t params_dirty;
    NodeXFrameCallback cb;
    void *user_data;
} NodeXVTDecoder;

static void vt_decoder_output_callback(
    void *decompressionOutputRefCon,
    void *sourceFrameRefCon,
    OSStatus status,
    VTDecodeInfoFlags infoFlags,
    CVImageBufferRef imageBuffer,
    CMTime presentationTimeStamp,
    CMTime presentationDuration
) {
    (void)sourceFrameRefCon;
    (void)infoFlags;
    (void)presentationDuration;
    if (status != noErr || !imageBuffer || !decompressionOutputRefCon) return;

    NodeXVTDecoder *dec = (NodeXVTDecoder *)decompressionOutputRefCon;
    if (!dec->cb) return;

    if (CVPixelBufferLockBaseAddress(imageBuffer, kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess) {
        return;
    }

    size_t width = CVPixelBufferGetWidth(imageBuffer);
    size_t height = CVPixelBufferGetHeight(imageBuffer);
    size_t srcStride = CVPixelBufferGetBytesPerRow(imageBuffer);
    uint8_t *srcBase = (uint8_t *)CVPixelBufferGetBaseAddress(imageBuffer);

    if (srcBase && width > 0 && height > 0) {
        size_t dstStride = width * 4;
        uint8_t *tight = NULL;
        const uint8_t *deliver = srcBase;
        if (srcStride != dstStride) {
            tight = (uint8_t *)malloc(dstStride * height);
            if (!tight) {
                CVPixelBufferUnlockBaseAddress(imageBuffer, kCVPixelBufferLock_ReadOnly);
                return;
            }
            for (size_t row = 0; row < height; row++) {
                memcpy(tight + row * dstStride, srcBase + row * srcStride, dstStride);
            }
            deliver = tight;
        }
        uint64_t pts_us = 0;
        if (CMTIME_IS_VALID(presentationTimeStamp)) {
            double sec = CMTimeGetSeconds(presentationTimeStamp);
            if (sec > 0.0) pts_us = (uint64_t)(sec * 1000000.0);
        }
        dec->cb(dec->user_data, deliver, (uint32_t)width, (uint32_t)height, pts_us);
        if (tight) free(tight);
    }

    CVPixelBufferUnlockBaseAddress(imageBuffer, kCVPixelBufferLock_ReadOnly);
}

static void replace_param(uint8_t **dst, size_t *dst_len, const uint8_t *src, size_t len, int32_t *dirty) {
    if (*dst && *dst_len == len && memcmp(*dst, src, len) == 0) return;
    if (*dst) free(*dst);
    *dst = (uint8_t *)malloc(len);
    if (*dst) {
        memcpy(*dst, src, len);
        *dst_len = len;
        *dirty = 1;
    } else {
        *dst_len = 0;
    }
}

static int ensure_decoder_session(NodeXVTDecoder *dec) {
    if (dec->session && !dec->params_dirty) return 1;
    if (dec->codec_type == 1) {
        if (!dec->sps || !dec->pps) return 0;
    } else {
        if (!dec->vps || !dec->sps || !dec->pps) return 0;
    }

    CMVideoFormatDescriptionRef newFmt = NULL;
    OSStatus st = noErr;
    if (dec->codec_type == 1) {
        const uint8_t *ptrs[2] = {dec->sps, dec->pps};
        const size_t sizes[2] = {dec->sps_len, dec->pps_len};
        st = CMVideoFormatDescriptionCreateFromH264ParameterSets(
            kCFAllocatorDefault, 2, ptrs, sizes, 4, &newFmt
        );
    } else {
        const uint8_t *ptrs[3] = {dec->vps, dec->sps, dec->pps};
        const size_t sizes[3] = {dec->vps_len, dec->sps_len, dec->pps_len};
        st = CMVideoFormatDescriptionCreateFromHEVCParameterSets(
            kCFAllocatorDefault, 3, ptrs, sizes, 4, NULL, &newFmt
        );
    }
    if (st != noErr || !newFmt) return 0;

    if (dec->session) {
        VTDecompressionSessionWaitForAsynchronousFrames(dec->session);
        VTDecompressionSessionInvalidate(dec->session);
        CFRelease(dec->session);
        dec->session = NULL;
    }
    if (dec->format_desc) {
        CFRelease(dec->format_desc);
        dec->format_desc = NULL;
    }
    dec->format_desc = newFmt;

    NSDictionary *dstAttrs = @{
        (__bridge NSString *)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA),
        (__bridge NSString *)kCVPixelBufferIOSurfacePropertiesKey: @{},
    };
    VTDecompressionOutputCallbackRecord cbRec;
    cbRec.decompressionOutputCallback = vt_decoder_output_callback;
    cbRec.decompressionOutputRefCon = dec;

    st = VTDecompressionSessionCreate(
        kCFAllocatorDefault,
        dec->format_desc,
        NULL,
        (__bridge CFDictionaryRef)dstAttrs,
        &cbRec,
        &dec->session
    );
    if (st != noErr || !dec->session) return 0;

    VTSessionSetProperty(dec->session, kVTDecompressionPropertyKey_RealTime, kCFBooleanTrue);
    dec->params_dirty = 0;
    return 1;
}

static size_t find_start_code(const uint8_t *data, size_t len, size_t start, size_t *sc_len) {
    for (size_t i = start; i + 3 <= len; i++) {
        if (data[i] == 0 && data[i + 1] == 0) {
            if (i + 4 <= len && data[i + 2] == 0 && data[i + 3] == 1) {
                *sc_len = 4;
                return i;
            }
            if (data[i + 2] == 1) {
                *sc_len = 3;
                return i;
            }
        }
    }
    *sc_len = 0;
    return len;
}

void *nodex_vt_dec_create(
    int32_t codec_type,
    NodeXFrameCallback cb,
    void *user_data
) {
    if (!cb) return NULL;
    NodeXVTDecoder *dec = (NodeXVTDecoder *)calloc(1, sizeof(NodeXVTDecoder));
    if (!dec) return NULL;
    dec->codec_type = (codec_type == 1) ? 1 : 2;
    dec->cb = cb;
    dec->user_data = user_data;
    return dec;
}

int32_t nodex_vt_dec_decode(
    void *handle,
    const uint8_t *annexb_data,
    size_t len,
    uint64_t pts_us
) {
    if (!handle || !annexb_data || len == 0) return -1;
    NodeXVTDecoder *dec = (NodeXVTDecoder *)handle;

    uint8_t *sample_buf = NULL;
    size_t sample_len = 0;
    size_t sample_cap = 0;

    size_t pos = 0;
    size_t sc_len = 0;
    size_t sc_pos = find_start_code(annexb_data, len, pos, &sc_len);

    while (sc_pos < len) {
        size_t nalu_start = sc_pos + sc_len;
        size_t next_sc_len = 0;
        size_t next_sc_pos = find_start_code(annexb_data, len, nalu_start, &next_sc_len);
        if (nalu_start < next_sc_pos) {
            const uint8_t *nalu = annexb_data + nalu_start;
            size_t nalu_len = next_sc_pos - nalu_start;
            if (dec->codec_type == 1) {
                uint8_t nalu_type = nalu[0] & 0x1F;
                if (nalu_type == 7) {
                    replace_param(&dec->sps, &dec->sps_len, nalu, nalu_len, &dec->params_dirty);
                } else if (nalu_type == 8) {
                    replace_param(&dec->pps, &dec->pps_len, nalu, nalu_len, &dec->params_dirty);
                } else if (nalu_type == 1 || nalu_type == 5) {
                    uint32_t be_len = (uint32_t)nalu_len;
                    uint8_t hdr[4] = {
                        (uint8_t)((be_len >> 24) & 0xFF),
                        (uint8_t)((be_len >> 16) & 0xFF),
                        (uint8_t)((be_len >> 8) & 0xFF),
                        (uint8_t)(be_len & 0xFF),
                    };
                    append_bytes(&sample_buf, &sample_len, &sample_cap, hdr, 4);
                    append_bytes(&sample_buf, &sample_len, &sample_cap, nalu, nalu_len);
                }
            } else {
                uint8_t nalu_type = (nalu[0] >> 1) & 0x3F;
                if (nalu_type == 32) {
                    replace_param(&dec->vps, &dec->vps_len, nalu, nalu_len, &dec->params_dirty);
                } else if (nalu_type == 33) {
                    replace_param(&dec->sps, &dec->sps_len, nalu, nalu_len, &dec->params_dirty);
                } else if (nalu_type == 34) {
                    replace_param(&dec->pps, &dec->pps_len, nalu, nalu_len, &dec->params_dirty);
                } else if (nalu_type <= 31) {
                    uint32_t be_len = (uint32_t)nalu_len;
                    uint8_t hdr[4] = {
                        (uint8_t)((be_len >> 24) & 0xFF),
                        (uint8_t)((be_len >> 16) & 0xFF),
                        (uint8_t)((be_len >> 8) & 0xFF),
                        (uint8_t)(be_len & 0xFF),
                    };
                    append_bytes(&sample_buf, &sample_len, &sample_cap, hdr, 4);
                    append_bytes(&sample_buf, &sample_len, &sample_cap, nalu, nalu_len);
                }
            }
        }
        sc_pos = next_sc_pos;
        sc_len = next_sc_len;
    }

    if (!sample_buf || sample_len == 0) {
        if (sample_buf) free(sample_buf);
        return 0;
    }

    if (!ensure_decoder_session(dec)) {
        free(sample_buf);
        return 0;
    }

    CMBlockBufferRef block = NULL;
    OSStatus st = CMBlockBufferCreateWithMemoryBlock(
        kCFAllocatorDefault,
        sample_buf,
        sample_len,
        kCFAllocatorNull,
        NULL,
        0,
        sample_len,
        0,
        &block
    );
    if (st != noErr || !block) {
        free(sample_buf);
        return (int32_t)st;
    }

    CMSampleTimingInfo timing;
    timing.duration = kCMTimeInvalid;
    timing.presentationTimeStamp = CMTimeMake((int64_t)pts_us, 1000000);
    timing.decodeTimeStamp = kCMTimeInvalid;

    CMSampleBufferRef sample = NULL;
    st = CMSampleBufferCreateReady(
        kCFAllocatorDefault,
        block,
        dec->format_desc,
        1,
        1,
        &timing,
        1,
        &sample_len,
        &sample
    );
    if (st == noErr && sample) {
        VTDecodeInfoFlags flagsOut = 0;
        // Synchronous decode (flags = 0) delivers the BGRA frame immediately with zero queueing lag.
        st = VTDecompressionSessionDecodeFrame(dec->session, sample, 0, NULL, &flagsOut);
        CFRelease(sample);
    }
    CFRelease(block);
    free(sample_buf);
    return (int32_t)st;
}

void nodex_vt_dec_destroy(void *handle) {
    if (!handle) return;
    NodeXVTDecoder *dec = (NodeXVTDecoder *)handle;
    if (dec->session) {
        VTDecompressionSessionWaitForAsynchronousFrames(dec->session);
        VTDecompressionSessionInvalidate(dec->session);
        CFRelease(dec->session);
    }
    if (dec->format_desc) CFRelease(dec->format_desc);
    if (dec->vps) free(dec->vps);
    if (dec->sps) free(dec->sps);
    if (dec->pps) free(dec->pps);
    free(dec);
}

// ---------------------------------------------------------------------------
// CGEvent Input Injection
// ---------------------------------------------------------------------------

void nodex_input_mouse_move(double x, double y, uint32_t button_mask) {
    CGPoint pt = CGPointMake(x, y);
    CGEventType type = kCGEventMouseMoved;
    CGMouseButton btn = kCGMouseButtonLeft;
    if (button_mask & 1) {
        type = kCGEventLeftMouseDragged;
        btn = kCGMouseButtonLeft;
    } else if (button_mask & 2) {
        type = kCGEventRightMouseDragged;
        btn = kCGMouseButtonRight;
    } else if (button_mask & 4) {
        type = kCGEventOtherMouseDragged;
        btn = kCGMouseButtonCenter;
    }
    CGEventRef ev = CGEventCreateMouseEvent(NULL, type, pt, btn);
    if (ev) {
        CGEventPost(kCGHIDEventTap, ev);
        CFRelease(ev);
    }
}

void nodex_input_mouse_button(double x, double y, uint32_t button, int32_t pressed, int32_t click_count) {
    CGPoint pt = CGPointMake(x, y);
    CGEventType type;
    CGMouseButton btn;
    if (button == 1) {
        btn = kCGMouseButtonRight;
        type = pressed ? kCGEventRightMouseDown : kCGEventRightMouseUp;
    } else if (button == 2) {
        btn = kCGMouseButtonCenter;
        type = pressed ? kCGEventOtherMouseDown : kCGEventOtherMouseUp;
    } else {
        btn = kCGMouseButtonLeft;
        type = pressed ? kCGEventLeftMouseDown : kCGEventLeftMouseUp;
    }
    CGEventRef ev = CGEventCreateMouseEvent(NULL, type, pt, btn);
    if (ev) {
        CGEventSetIntegerValueField(ev, kCGMouseEventClickState, click_count > 0 ? click_count : 1);
        CGEventPost(kCGHIDEventTap, ev);
        CFRelease(ev);
    }
}

void nodex_input_scroll(double dx, double dy) {
    CGEventRef ev = CGEventCreateScrollWheelEvent(
        NULL,
        kCGScrollEventUnitPixel,
        2,
        (int32_t)dy,
        (int32_t)dx
    );
    if (ev) {
        CGEventPost(kCGHIDEventTap, ev);
        CFRelease(ev);
    }
}

static int is_macos_modifier_vk(uint16_t vk_code) {
    switch (vk_code) {
        case 0x36: // Right Command
        case 0x37: // Left Command
        case 0x38: // Left Shift
        case 0x3A: // Left Option
        case 0x3B: // Left Control
        case 0x3C: // Right Shift
        case 0x3D: // Right Option
        case 0x3E: // Right Control
            return 1;
        default:
            return 0;
    }
}

void nodex_input_key(uint16_t vk_code, int32_t pressed, uint32_t modifiers_mask) {
    CGEventRef ev = CGEventCreateKeyboardEvent(NULL, (CGKeyCode)vk_code, pressed ? true : false);
    if (!ev) return;
    if (is_macos_modifier_vk(vk_code)) {
        CGEventSetType(ev, kCGEventFlagsChanged);
    }
    CGEventFlags flags = 0;
    if (modifiers_mask & (1 << 0)) flags |= kCGEventFlagMaskShift;
    if (modifiers_mask & (1 << 1)) flags |= kCGEventFlagMaskControl;
    if (modifiers_mask & (1 << 2)) flags |= kCGEventFlagMaskAlternate;
    if (modifiers_mask & (1 << 3)) flags |= kCGEventFlagMaskCommand;
    CGEventSetFlags(ev, flags);
    CGEventPost(kCGHIDEventTap, ev);
    CFRelease(ev);
}

void nodex_input_key_unicode(uint16_t vk_code, uint16_t utf16_char, int32_t pressed, uint32_t modifiers_mask) {
    CGEventRef ev = CGEventCreateKeyboardEvent(NULL, (CGKeyCode)vk_code, pressed ? true : false);
    if (!ev) return;
    if (is_macos_modifier_vk(vk_code)) {
        CGEventSetType(ev, kCGEventFlagsChanged);
    }
    if (utf16_char != 0) {
        UniChar c = (UniChar)utf16_char;
        CGEventKeyboardSetUnicodeString(ev, 1, &c);
    }
    CGEventFlags flags = 0;
    if (modifiers_mask & (1 << 0)) flags |= kCGEventFlagMaskShift;
    if (modifiers_mask & (1 << 1)) flags |= kCGEventFlagMaskControl;
    if (modifiers_mask & (1 << 2)) flags |= kCGEventFlagMaskAlternate;
    if (modifiers_mask & (1 << 3)) flags |= kCGEventFlagMaskCommand;
    CGEventSetFlags(ev, flags);
    CGEventPost(kCGHIDEventTap, ev);
    CFRelease(ev);
}

void nodex_input_unicode_str(const uint16_t *chars, size_t len) {
    if (!chars || len == 0) return;
    CGEventRef down = CGEventCreateKeyboardEvent(NULL, 0, true);
    if (down) {
        CGEventKeyboardSetUnicodeString(down, (UniCharCount)len, (const UniChar *)chars);
        CGEventPost(kCGHIDEventTap, down);
        CFRelease(down);
    }
    usleep(12 * 1000);
    CGEventRef up = CGEventCreateKeyboardEvent(NULL, 0, false);
    if (up) {
        CGEventKeyboardSetUnicodeString(up, (UniCharCount)len, (const UniChar *)chars);
        CGEventPost(kCGHIDEventTap, up);
        CFRelease(up);
    }
}
