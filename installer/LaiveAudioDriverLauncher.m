#import <AppKit/AppKit.h>

static NSData *Fetch(NSString *path) {
    NSTask *curl = [NSTask new];
    curl.executableURL = [NSURL fileURLWithPath:@"/usr/bin/curl"];
    curl.arguments = @[@"--noproxy", @"*", @"--fail", @"--silent", @"--max-time", @"1",
                       @"--max-filesize", @"16384",
                       [@"http://127.0.0.1:7320" stringByAppendingString:path]];
    NSPipe *output = [NSPipe pipe];
    curl.standardOutput = output;
    curl.standardError = NSFileHandle.fileHandleWithNullDevice;
    if (![curl launchAndReturnError:NULL]) {
        return nil;
    }
    NSData *bytes = [output.fileHandleForReading readDataToEndOfFile];
    [curl waitUntilExit];
    return curl.terminationStatus == 0 ? bytes : nil;
}

static NSURL *ServerPanel(void) {
    NSData *data = Fetch(@"/api/info");
    if (!data) {
        return nil;
    }
    id info = [NSJSONSerialization JSONObjectWithData:data options:0 error:NULL];
    if (![info isKindOfClass:NSDictionary.class] ||
        ![info[@"app_id"] isEqual:@"com.laive.audio"] ||
        ![info[@"panel_api"] isEqual:@2] ||
        ![info[@"ws_path"] isEqual:@"/ws"] ||
        ![info[@"lan_url"] isKindOfClass:NSString.class] ||
        !Fetch(@"/")) {
        return nil;
    }
    NSString *address = info[@"lan_url"];
    if ([address isEqualToString:@"http://localhost:7320"] ||
        [address isEqualToString:@"http://localhost:7320/"]) {
        return [NSURL URLWithString:@"http://localhost:7320/"];
    }
    NSURLComponents *url = [NSURLComponents componentsWithString:address];
    if (![url.scheme isEqualToString:@"https"] || !url.host.length ||
        url.user || url.password || url.query || url.fragment ||
        (url.path.length && ![url.path isEqualToString:@"/"])) {
        return nil;
    }
    return url.URL;
}

static BOOL StartServer(NSError **error) {
    NSURL *logs = [[NSURL fileURLWithPath:NSHomeDirectory()]
        URLByAppendingPathComponent:@"Library/Logs/LaiveAudioDriver"];
    NSFileManager *files = NSFileManager.defaultManager;
    if (!logs || ![files createDirectoryAtURL:logs withIntermediateDirectories:YES attributes:nil error:error]) {
        return NO;
    }
    NSURL *log = [logs URLByAppendingPathComponent:@"server.log"];
    if (![files fileExistsAtPath:log.path] && ![files createFileAtPath:log.path contents:nil attributes:nil]) {
        return NO;
    }
    NSFileHandle *logFile = [NSFileHandle fileHandleForWritingToURL:log error:error];
    if (!logFile || ![logFile seekToEndReturningOffset:NULL error:error]) {
        return NO;
    }

    NSURL *resources = NSBundle.mainBundle.resourceURL;
    NSTask *server = [NSTask new];
    server.executableURL = [resources URLByAppendingPathComponent:@"laive-server"];
    server.currentDirectoryURL = resources;
    server.standardOutput = logFile;
    server.standardError = logFile;
    return [server launchAndReturnError:error];
}

int main(void) {
    @autoreleasepool {
        NSURL *panel = ServerPanel();
        if (!panel) {
            NSError *error = nil;
            if (StartServer(&error)) {
                NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:8];
                while ([deadline timeIntervalSinceNow] > 0) {
                    panel = ServerPanel();
                    if (panel) {
                        break;
                    }
                    [NSThread sleepForTimeInterval:0.2];
                }
            }
            if (!panel) {
                NSApplication *application = NSApplication.sharedApplication;
                [application setActivationPolicy:NSApplicationActivationPolicyRegular];
                [application activateIgnoringOtherApps:YES];
                NSAlert *alert = [NSAlert new];
                alert.alertStyle = NSAlertStyleCritical;
                alert.messageText = @"Não foi possível iniciar o motor do Laive";
                alert.informativeText = error.localizedDescription ?:
                    @"Confira a porta 7320 e o arquivo server.log em ~/Library/Logs/LaiveAudioDriver.";
                [alert runModal];
                return 1;
            }
        }
        return [NSWorkspace.sharedWorkspace openURL:panel] ? 0 : 1;
    }
}
