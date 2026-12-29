// Apple-only implementation of the plugin's element-based protocol.
// No AppleScript, private AX symbols, screen recording or global event taps.
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <CommonCrypto/CommonDigest.h>
#import <libproc.h>
#import <unistd.h>

typedef bool (*StopFn)(const void *);
typedef struct {
    StopFn stopped;
    const void *context;
    NSTimeInterval deadline;
    int remaining;
} Request;

static bool expired(Request *r) {
    return r->stopped(r->context) || NSProcessInfo.processInfo.systemUptime > r->deadline;
}

static id readAX(AXUIElementRef node, CFStringRef attr) {
    CFTypeRef value = NULL;
    if (AXUIElementCopyAttributeValue(node, attr, &value) != kAXErrorSuccess) return nil;
    return CFBridgingRelease(value);
}

static NSString *label(AXUIElementRef node, CFStringRef attr) {
    id s = readAX(node, attr);
    if (![s isKindOfClass:NSString.class]) return @"";
    return [s length] <= 160 ? s : [s substringWithRange:[s rangeOfComposedCharacterSequencesForRange:NSMakeRange(0, 160)]];
}

static NSArray *children(AXUIElementRef node, CFStringRef attr, int limit) {
    CFArrayRef values = NULL;
    CFIndex count = 0;
    if (limit <= 0 || AXUIElementGetAttributeValueCount(node, attr, &count) || count <= 0 ||
        AXUIElementCopyAttributeValues(node, attr, 0, MIN(count, limit), &values)) return @[];
    return CFBridgingRelease(values);
}

static NSString *digest(NSArray *fields) {
    NSData *data = [NSJSONSerialization dataWithJSONObject:fields options:0 error:NULL];
    unsigned char hash[CC_SHA256_DIGEST_LENGTH];
    CC_SHA256(data.bytes, (CC_LONG)data.length, hash);
    NSMutableString *s = [NSMutableString string];
    for (int i = 0; i < 16; i++) [s appendFormat:@"%02x", hash[i]];
    return s;
}

static bool bounds(AXUIElementRef node, CGRect *rect) {
    id p = readAX(node, kAXPositionAttribute), size = readAX(node, kAXSizeAttribute);
    if (!p || !size || CFGetTypeID((__bridge CFTypeRef)p) != AXValueGetTypeID() ||
        CFGetTypeID((__bridge CFTypeRef)size) != AXValueGetTypeID()) return false;
    return AXValueGetValue((__bridge AXValueRef)p, kAXValueCGPointType, &rect->origin)
        && AXValueGetValue((__bridge AXValueRef)size, kAXValueCGSizeType, &rect->size)
        && !CGRectIsEmpty(*rect) && !CGRectIsInfinite(*rect);
}

static bool owned(pid_t pid) {
    struct proc_bsdinfo info = {0};
    return pid > 1 && pid != getpid() &&
        proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, sizeof(info)) == sizeof(info) &&
        info.pbi_uid == getuid() && info.pbi_ruid == getuid();
}

static NSNumber *windowID(AXUIElementRef window, pid_t pid) {
    CGRect rect;
    if (!bounds(window, &rect)) return nil;
    NSString *key = digest(@[@(pid), label(window, kAXIdentifierAttribute),
        label(window, kAXTitleAttribute), @(rect.origin.x), @(rect.origin.y),
        @(rect.size.width), @(rect.size.height)]);
    // 52 bits survive JSON numbers. Geometry/title changes invalidate the handle.
    return @(strtoull([[key substringToIndex:13] UTF8String], NULL, 16));
}

static void walk(AXUIElementRef node, pid_t pid, NSString *path, int depth, Request *r,
                 NSMutableArray *elements, NSMutableDictionary *targets, NSString *wanted) {
    if (r->remaining-- <= 0 || depth > 14 || expired(r)) return;
    pid_t owner = 0;
    if (AXUIElementGetPid(node, &owner) || owner != pid) return;
    NSString *role = label(node, kAXRoleAttribute);
    if (!role.length || [label(node, kAXSubroleAttribute) isEqual:@"AXSecureTextField"]) return;
    NSString *name = label(node, kAXTitleAttribute);
    if (!name.length) name = label(node, kAXDescriptionAttribute);
    NSString *token = digest(@[path, role, name, label(node, kAXIdentifierAttribute)]);
    if (wanted) {
        if ([token isEqual:wanted]) targets[token] = (__bridge id)node;
    } else {
        NSMutableDictionary *item = [@{@"element_token":token, @"role":role, @"name":name,
            @"focused":@([readAX(node, kAXFocusedAttribute) boolValue])} mutableCopy];
        if ([role isEqual:@"AXTextField"] || [role isEqual:@"AXTextArea"] || [role isEqual:@"AXStaticText"])
            item[@"text"] = label(node, kAXValueAttribute);
        [elements addObject:item];
    }
    int index = 0;
    for (id child in children(node, kAXChildrenAttribute, r->remaining)) {
        if (expired(r) || r->remaining <= 0 || targets.count) break;
        if (CFGetTypeID((__bridge CFTypeRef)child) != AXUIElementGetTypeID()) continue;
        walk((__bridge AXUIElementRef)child, pid, [path stringByAppendingFormat:@"/%d",index++],
             depth + 1, r, elements, targets, wanted);
    }
}

static NSDictionary *action(NSDictionary *req, AXUIElementRef app, AXUIElementRef win,
                            AXUIElementRef node, Request *r) {
    pid_t pid = [req[@"pid"] intValue];
    if (!owned(pid) || ![windowID(win,pid) isEqual:req[@"window_id"]] || expired(r)) return nil;
    NSString *op = req[@"action"];
    if ([op isEqual:@"restore"]) {
        if ([readAX(win, kAXMinimizedAttribute) boolValue] &&
            AXUIElementSetAttributeValue(win, kAXMinimizedAttribute, kCFBooleanFalse) == kAXErrorSuccess) {
            AXUIElementPerformAction(win, kAXRaiseAction);
            return @{@"route":@"ax_restore", @"effect":@"restored"};
        }
        return nil;
    }
    if ([req[@"delivery_mode"] isEqual:@"background"]) {
        Boolean writable = false;
        if ([op isEqual:@"click"] && !expired(r)) {
            AXError err = AXUIElementPerformAction(node, kAXPressAction);
            if (err != kAXErrorActionUnsupported && err != kAXErrorNotImplemented)
                return @{@"route":@"ax_press", @"effect":@"unverifiable"};
        } else if ([op isEqual:@"type"] &&
                   !AXUIElementIsAttributeSettable(node, kAXValueAttribute, &writable)
                   && writable && !expired(r)) {
            AXUIElementSetAttributeValue(node, kAXValueAttribute, (__bridge CFTypeRef)req[@"text"]);
            return @{@"route":@"ax_selected_text", @"effect":@"unverifiable"};
        }
        return @{@"route":@"ax", @"effect":@"refused", @"code":@"background_unavailable"};
    }
    if (!CGPreflightPostEventAccess() || ![req[@"delivery_mode"] isEqual:@"foreground"]) return nil;
    CGEventRef first = NULL, last = NULL;
    if ([op isEqual:@"key"] || [op isEqual:@"type"]) {
        if (![readAX(node,kAXFocusedAttribute) boolValue]) return nil;
        NSDictionary *codes = @{@"enter":@36, @"return":@36, @"escape":@53, @"tab":@48, @"space":@49,
            @"backspace":@51, @"delete":@117, @"left":@123, @"right":@124, @"down":@125, @"up":@126};
        BOOL typing = [op isEqual:@"type"];
        NSNumber *code = typing ? @0 : codes[[req[@"key"] lowercaseString]];
        if (!code) return nil;
        first = CGEventCreateKeyboardEvent(NULL, code.unsignedShortValue, true);
        last = CGEventCreateKeyboardEvent(NULL, code.unsignedShortValue, false);
        if (typing && first && last) {
            NSString *text = req[@"text"];
            if (![label(node,kAXRoleAttribute) isEqual:@"AXTextField"] && ![label(node,kAXRoleAttribute) isEqual:@"AXTextArea"]) {
                CFRelease(first); CFRelease(last); return nil;
            }
            if (!text.length || text.length > 20) { CFRelease(first); CFRelease(last); return nil; }
            UniChar chars[20];
            [text getCharacters:chars range:NSMakeRange(0,text.length)];
            CGEventKeyboardSetUnicodeString(first,text.length,chars);
            CGEventKeyboardSetUnicodeString(last,text.length,chars);
        }
    } else {
        CGRect rect, frame;
        if (!bounds(node,&rect) || !bounds(win,&frame)) return nil;
        CGPoint pt = CGPointMake(CGRectGetMidX(rect),CGRectGetMidY(rect));
        if (!CGRectContainsPoint(frame,pt)) return nil;
        AXUIElementRef system = AXUIElementCreateSystemWide(), hit = NULL;
        AXError err = AXUIElementCopyElementAtPosition(system,pt.x,pt.y,&hit);
        CFRelease(system);
        if (err || !hit) return nil;
        BOOL same = CFEqual(hit,node);
        CFRelease(hit);
        if (!same) return nil;
        if ([op isEqual:@"click"]) {
            first = CGEventCreateMouseEvent(NULL,kCGEventLeftMouseDown,pt,kCGMouseButtonLeft);
            last = CGEventCreateMouseEvent(NULL,kCGEventLeftMouseUp,pt,kCGMouseButtonLeft);
        } else if ([op isEqual:@"scroll"]) {
            NSString *dir = req[@"direction"];
            int n = [req[@"amount"] isKindOfClass:NSNumber.class] ? [req[@"amount"] intValue] : 3;
            int y = [dir isEqual:@"up"] ? n : [dir isEqual:@"down"] ? -n : 0;
            int x = [dir isEqual:@"left"] ? n : [dir isEqual:@"right"] ? -n : 0;
            first = CGEventCreateScrollWheelEvent(NULL,kCGScrollEventUnitLine,2,y,x);
            if (first) CGEventSetLocation(first,pt);
        }
    }
    id focused = readAX(app,kAXFocusedWindowAttribute);
    BOOL deliver = first && (last || [op isEqual:@"scroll"]) && focused &&
        CFEqual((__bridge CFTypeRef)focused,win) && NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier == pid &&
        !expired(r);
    if (deliver) {
        CGEventSetFlags(first,0);
        CGEventPostToPid(pid,first);
        if (last) { CGEventSetFlags(last,0); CGEventPostToPid(pid,last); }
    }
    if (first) CFRelease(first);
    if (last) CFRelease(last);
    return deliver ? @{@"route":@"cg_event", @"effect":@"unverifiable"} : nil;
}

static NSDictionary *run(NSDictionary *req, Request *r) {
    if (!AXIsProcessTrusted()) return nil;
    if ([req[@"action"] isEqual:@"probe"])
        return @{@"ready":@YES, @"foreground":@(CGPreflightPostEventAccess())};
    BOOL list = [req[@"action"] isEqual:@"windows"];
    NSMutableArray *windows = [NSMutableArray array];
    for (NSRunningApplication *running in NSWorkspace.sharedWorkspace.runningApplications) {
        pid_t pid = running.processIdentifier;
        if (expired(r) || windows.count >= 256) break;
        if ((!list && pid != [req[@"pid"] intValue]) || !owned(pid)) continue;
        id application = CFBridgingRelease(AXUIElementCreateApplication(pid));
        AXUIElementRef app = (__bridge AXUIElementRef)application;
        if (!app) continue;
        AXUIElementSetMessagingTimeout(app,0.4);
        NSMutableArray *matches = [NSMutableArray array];
        for (id w in children(app,kAXWindowsAttribute,64)) {
            if (expired(r) || windows.count >= 256) break;
            if (CFGetTypeID((__bridge CFTypeRef)w) != AXUIElementGetTypeID()) continue;
            AXUIElementRef win = (__bridge AXUIElementRef)w;
            NSNumber *wid = windowID(win,pid);
            if (!wid) continue;
            if (list) [windows addObject:@{@"pid":@(pid),@"window_id":wid,@"title":label(win,kAXTitleAttribute),
                @"minimized":@([readAX(win,kAXMinimizedAttribute) boolValue])}];
            else if ([wid isEqual:req[@"window_id"]]) [matches addObject:w];
        }
        if (list) continue;
        if (matches.count != 1 || expired(r)) return nil;
        AXUIElementRef win = (__bridge AXUIElementRef)matches.firstObject;
        if ([req[@"action"] isEqual:@"restore"])
            return action(req, app, win, win, r);
        BOOL observe = [req[@"action"] isEqual:@"observe"];
        NSMutableDictionary *targets = [NSMutableDictionary dictionary];
        NSMutableArray *elements = [NSMutableArray array];
        walk(win,pid,[req[@"window_id"] stringValue],0,r,elements,targets,observe ? nil : req[@"element_token"]);
        if (observe) return @{@"pid":@(pid),@"window_id":req[@"window_id"],@"elements":elements};
        id target = targets[req[@"element_token"]];
        return target ? action(req,app,win,(__bridge AXUIElementRef)target,r) : nil;
    }
    return list ? @{@"windows":windows} : nil;
}

char *da_ax_request(const char *body, const void *context, StopFn stopped) {
    @autoreleasepool {
        @try {
            Request r = {stopped,context,NSProcessInfo.processInfo.systemUptime + 8,240};
            NSData *json = [NSData dataWithBytes:body length:strlen(body)];
            NSDictionary *req = [NSJSONSerialization JSONObjectWithData:json options:0 error:NULL];
            NSDictionary *output = req ? run(req,&r) : nil;
            if (!output) return NULL;
            NSData *data = [NSJSONSerialization dataWithJSONObject:output options:0 error:NULL];
            NSString *s = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
            return s ? strdup(s.UTF8String) : NULL;
        } @catch (NSException *exception) { return NULL; }
    }
}

void da_ax_free(char *value) { free(value); }
