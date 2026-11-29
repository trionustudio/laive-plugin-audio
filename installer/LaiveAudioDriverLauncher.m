#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>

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

static BOOL IsPanelURL(NSURL *url) {
    return [url.scheme isEqualToString:@"http"] && [url.host isEqualToString:@"localhost"] &&
           url.port.integerValue == 7320 && !url.user && !url.password;
}

static void AddMenu(NSMenu *bar, NSString *title, NSArray<NSArray<NSString *> *> *items) {
    NSMenu *menu = [[NSMenu alloc] initWithTitle:title];
    for (NSArray<NSString *> *item in items) {
        [menu addItemWithTitle:item[0] action:NSSelectorFromString(item[1]) keyEquivalent:item[2]];
    }
    NSMenuItem *entry = [NSMenuItem new];
    entry.submenu = menu;
    [bar addItem:entry];
}

@interface LaiveAppDelegate : NSObject <NSApplicationDelegate, WKNavigationDelegate, WKUIDelegate>
@property(nonatomic, strong) NSWindow *window;
@property(nonatomic, strong) WKWebView *webView;
@property(nonatomic, strong) NSURL *panel;
@end

@implementation LaiveAppDelegate

- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    NSMenu *bar = [NSMenu new];
    AddMenu(bar, @"Laive Audio Driver", @[@[@"Encerrar Laive Audio Driver", @"terminate:", @"q"]]);
    AddMenu(bar, @"Editar", @[
        @[@"Desfazer", @"undo:", @"z"], @[@"Refazer", @"redo:", @"Z"],
        @[@"Cortar", @"cut:", @"x"], @[@"Copiar", @"copy:", @"c"],
        @[@"Colar", @"paste:", @"v"], @[@"Selecionar tudo", @"selectAll:", @"a"]]);
    AddMenu(bar, @"Janela", @[
        @[@"Minimizar", @"performMiniaturize:", @"m"], @[@"Fechar", @"performClose:", @"w"]]);
    NSApp.mainMenu = bar;

    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    config.mediaTypesRequiringUserActionForPlayback = WKAudiovisualMediaTypeNone;
    self.webView = [[WKWebView alloc] initWithFrame:NSZeroRect configuration:config];
    self.webView.navigationDelegate = self;
    self.webView.UIDelegate = self;

    NSWindowStyleMask style = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                              NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable;
    self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 1400, 860)
                                              styleMask:style
                                                backing:NSBackingStoreBuffered
                                                  defer:NO];
    self.window.title = @"Laive Áudio Driver";
    self.window.minSize = NSMakeSize(900, 560);
    self.window.releasedWhenClosed = NO;
    self.window.backgroundColor = [NSColor colorWithSRGBRed:0.165 green:0.176 blue:0.184 alpha:1];
    self.window.contentView = self.webView;
    [self.window center];
    [self.window setFrameAutosaveName:@"LaiveMainWindow"];
    [self.webView loadRequest:[NSURLRequest requestWithURL:self.panel]];
    [self.window makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)sender {
    return YES;
}

- (BOOL)applicationShouldHandleReopen:(NSApplication *)sender hasVisibleWindows:(BOOL)visible {
    [self.window makeKeyAndOrderFront:nil];
    return YES;
}

// O painel só navega dentro de localhost:7320. Qualquer outro link abre no navegador padrão.
- (void)webView:(WKWebView *)webView
    decidePolicyForNavigationAction:(WKNavigationAction *)action
                    decisionHandler:(void (^)(WKNavigationActionPolicy))decisionHandler {
    NSURL *url = action.request.URL;
    if (IsPanelURL(url) || [url.scheme isEqualToString:@"about"]) {
        decisionHandler(WKNavigationActionPolicyAllow);
        return;
    }
    if ([url.scheme isEqualToString:@"https"] || [url.scheme isEqualToString:@"http"]) {
        [NSWorkspace.sharedWorkspace openURL:url];
    }
    decisionHandler(WKNavigationActionPolicyCancel);
}

- (WKWebView *)webView:(WKWebView *)webView
    createWebViewWithConfiguration:(WKWebViewConfiguration *)configuration
               forNavigationAction:(WKNavigationAction *)action
                    windowFeatures:(WKWindowFeatures *)windowFeatures {
    NSURL *url = action.request.URL;
    if ([url.scheme isEqualToString:@"https"] || [url.scheme isEqualToString:@"http"]) {
        [NSWorkspace.sharedWorkspace openURL:url];
    }
    return nil;
}

@end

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
        if (![panel.scheme isEqualToString:@"http"]) {
            // Painel remoto HTTPS (WorkOS): abre no navegador, onde o login funciona.
            return [NSWorkspace.sharedWorkspace openURL:panel] ? 0 : 1;
        }
        NSApplication *application = NSApplication.sharedApplication;
        [application setActivationPolicy:NSApplicationActivationPolicyRegular];
        LaiveAppDelegate *delegate = [LaiveAppDelegate new];
        delegate.panel = panel;
        application.delegate = delegate;
        [application run];
        return 0;
    }
}
