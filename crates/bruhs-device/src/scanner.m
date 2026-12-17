#import <AVFoundation/AVFoundation.h>
#import <UIKit/UIKit.h>

typedef void (^ScanCompletion)(NSString *code, NSString *failure);
static NSString *const unavailable = @"Camera unavailable. Paste the pairing link instead.";

@interface BruhsScanner : UIViewController <AVCaptureMetadataOutputObjectsDelegate>
@property(nonatomic, copy) ScanCompletion completion;
@property(nonatomic, strong) AVCaptureSession *session;
@property(nonatomic, strong) AVCaptureVideoPreviewLayer *preview;
@property(nonatomic, strong) dispatch_queue_t captureQueue;
@property(nonatomic, strong) UILabel *hint;
@end

@implementation BruhsScanner

- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = UIColor.blackColor;
    self.overrideUserInterfaceStyle = UIUserInterfaceStyleDark;
    self.captureQueue = dispatch_queue_create("dev.bruhs.mobile.scanner", DISPATCH_QUEUE_SERIAL);
    self.session = [AVCaptureSession new];
    self.preview = [AVCaptureVideoPreviewLayer layerWithSession:self.session];
    self.preview.videoGravity = AVLayerVideoGravityResizeAspectFill;
    [self.view.layer addSublayer:self.preview];

    UIButtonConfiguration *style = UIButtonConfiguration.filledButtonConfiguration;
    style.title = @"Cancel";
    style.baseBackgroundColor = [UIColor colorWithWhite:0.08 alpha:0.88];
    style.baseForegroundColor = UIColor.whiteColor;
    UIButton *cancel = [UIButton buttonWithConfiguration:style primaryAction:nil];
    [cancel addTarget:self action:@selector(cancel) forControlEvents:UIControlEventTouchUpInside];
    self.hint = [UILabel new];
    self.hint.text = @"Point at the pairing QR code on your computer.";
    self.hint.numberOfLines = 0;
    self.hint.textAlignment = NSTextAlignmentCenter;
    self.hint.font = [[UIFontMetrics defaultMetrics] scaledFontForFont:
        [UIFont monospacedSystemFontOfSize:16 weight:UIFontWeightMedium]];
    self.hint.adjustsFontForContentSizeCategory = YES;
    self.hint.textColor = UIColor.whiteColor;
    UIView *panel = [UIView new];
    panel.backgroundColor = style.baseBackgroundColor;
    panel.layer.cornerRadius = 14;
    [panel addSubview:self.hint];
    [self.view addSubview:cancel];
    [self.view addSubview:panel];
    for (UIView *view in @[cancel, panel, self.hint]) view.translatesAutoresizingMaskIntoConstraints = NO;
    UILayoutGuide *safe = self.view.safeAreaLayoutGuide;
    [NSLayoutConstraint activateConstraints:@[
        [cancel.leadingAnchor constraintEqualToAnchor:safe.leadingAnchor constant:16],
        [cancel.topAnchor constraintEqualToAnchor:safe.topAnchor constant:8],
        [cancel.heightAnchor constraintGreaterThanOrEqualToConstant:44],
        [panel.bottomAnchor constraintEqualToAnchor:safe.bottomAnchor constant:-20],
        [panel.centerXAnchor constraintEqualToAnchor:safe.centerXAnchor],
        [panel.widthAnchor constraintLessThanOrEqualToAnchor:safe.widthAnchor constant:-40],
        [panel.topAnchor constraintGreaterThanOrEqualToAnchor:cancel.bottomAnchor constant:8],
        [self.hint.topAnchor constraintEqualToAnchor:panel.topAnchor constant:14],
        [self.hint.bottomAnchor constraintEqualToAnchor:panel.bottomAnchor constant:-14],
        [self.hint.leadingAnchor constraintEqualToAnchor:panel.leadingAnchor constant:16],
        [self.hint.trailingAnchor constraintEqualToAnchor:panel.trailingAnchor constant:-16]
    ]];
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserver:self selector:@selector(cameraFailed:) name:AVCaptureSessionRuntimeErrorNotification object:self.session];
    [center addObserver:self selector:@selector(background:) name:UIApplicationDidEnterBackgroundNotification object:nil];
}

- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    self.preview.frame = self.view.bounds;
    UIWindowScene *scene = self.view.window.windowScene;
    if (!scene) return;
    UIInterfaceOrientation orientation;
    if (@available(iOS 26.0, *)) orientation = scene.effectiveGeometry.interfaceOrientation;
    else orientation = scene.interfaceOrientation;
    AVCaptureConnection *connection = self.preview.connection;
    if (@available(iOS 17.0, *)) {
        CGFloat angle = orientation == UIInterfaceOrientationLandscapeLeft ? 180 :
            orientation == UIInterfaceOrientationLandscapeRight ? 0 :
            orientation == UIInterfaceOrientationPortraitUpsideDown ? 270 : 90;
        if ([connection isVideoRotationAngleSupported:angle]) connection.videoRotationAngle = angle;
    } else if (connection.isVideoOrientationSupported && orientation != UIInterfaceOrientationUnknown) {
        connection.videoOrientation = (AVCaptureVideoOrientation)orientation;
    }
}

- (void)viewDidAppear:(BOOL)animated {
    [super viewDidAppear:animated];
    if (!self.completion || self.session.inputs.count) return;
    if (![AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeVideo]) {
        [self finish:nil failure:unavailable];
        return;
    }
    [AVCaptureDevice requestAccessForMediaType:AVMediaTypeVideo completionHandler:^(BOOL granted) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (!self.completion) return;
            if (!granted) {
                [self finish:nil failure:@"Allow camera access in Settings or paste the pairing link."];
                return;
            }
            dispatch_async(self.captureQueue, ^{ [self startCamera]; });
        });
    }];
}

// Session configuration and blocking start/stop are serialized away from UIKit.
- (void)startCamera {
    AVCaptureDevice *device = [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeVideo];
    AVCaptureDeviceInput *input = device ? [AVCaptureDeviceInput deviceInputWithDevice:device error:NULL] : nil;
    AVCaptureMetadataOutput *output = [AVCaptureMetadataOutput new];
    if (input && [self.session canAddInput:input]) {
        [self.session addInput:input];
        if ([self.session canAddOutput:output]) {
            [self.session addOutput:output];
            if ([output.availableMetadataObjectTypes containsObject:AVMetadataObjectTypeQRCode]) {
                [output setMetadataObjectsDelegate:self queue:dispatch_get_main_queue()];
                output.metadataObjectTypes = @[AVMetadataObjectTypeQRCode];
                [self.session startRunning];
                dispatch_async(dispatch_get_main_queue(), ^{ [self.view setNeedsLayout]; });
                return;
            }
        }
    }
    dispatch_async(dispatch_get_main_queue(), ^{ [self finish:nil failure:unavailable]; });
}

- (void)captureOutput:(AVCaptureOutput *)output didOutputMetadataObjects:(NSArray<AVMetadataObject *> *)objects
       fromConnection:(AVCaptureConnection *)connection {
    if (!self.completion || objects.count == 0) return;
    if (objects.count > 1) {
        self.hint.text = @"Keep just one pairing code in view.";
        return;
    }
    AVMetadataMachineReadableCodeObject *qr = (AVMetadataMachineReadableCodeObject *)objects.firstObject;
    if (qr.stringValue.length) [self finish:qr.stringValue failure:nil];
}

- (void)cameraFailed:(NSNotification *)notification {
    dispatch_async(dispatch_get_main_queue(), ^{ [self finish:nil failure:unavailable]; });
}

- (void)background:(NSNotification *)notification { [self cancel]; }
- (void)cancel { [self finish:nil failure:nil]; }

- (void)finish:(NSString *)code failure:(NSString *)failure {
    ScanCompletion done = self.completion;
    if (!done) return;
    self.completion = nil;
    AVCaptureSession *session = self.session;
    dispatch_async(self.captureQueue, ^{ [session stopRunning]; });
    [self dismissViewControllerAnimated:!UIAccessibilityIsReduceMotionEnabled() completion:^{
        done(code, failure);
    }];
}
@end

void bruhs_scan(UIViewController *root, ScanCompletion completion) {
    BruhsScanner *scanner = [BruhsScanner new];
    scanner.completion = completion;
    scanner.modalPresentationStyle = UIModalPresentationFullScreen;
    [root presentViewController:scanner animated:!UIAccessibilityIsReduceMotionEnabled() completion:nil];
}

// If iOS declines a programmatic read, keep paste under the user's control.
// The field also supports the system edit menu and external keyboards on iOS 15.
static void enterSecret(UIViewController *root, ScanCompletion completion, NSString *title,
                        NSString *message, NSString *identifier, UIKeyboardType keyboard) {
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:title
        message:message preferredStyle:UIAlertControllerStyleAlert];
    [alert addTextFieldWithConfigurationHandler:^(UITextField *field) {
        field.placeholder = title;
        if (identifier) field.accessibilityIdentifier = identifier;
        field.keyboardType = keyboard;
        field.autocorrectionType = UITextAutocorrectionTypeNo;
        field.autocapitalizationType = UITextAutocapitalizationTypeNone;
        field.secureTextEntry = YES;
        if (@available(iOS 16.0, *)) {
            UIPasteControlConfiguration *style = [UIPasteControlConfiguration new];
            style.displayMode = UIPasteControlDisplayModeIconAndLabel;
            style.baseBackgroundColor = [UIColor colorWithRed:0.87 green:0.42 blue:0.08 alpha:1];
            style.baseForegroundColor = UIColor.blackColor;
            UIPasteControl *paste = [[UIPasteControl alloc] initWithConfiguration:style];
            paste.target = field;
            UIView *bar = [[UIView alloc] initWithFrame:CGRectMake(0, 0, 0, 52)];
            bar.autoresizingMask = UIViewAutoresizingFlexibleWidth;
            paste.translatesAutoresizingMaskIntoConstraints = NO;
            [bar addSubview:paste];
            [NSLayoutConstraint activateConstraints:@[
                [paste.centerXAnchor constraintEqualToAnchor:bar.centerXAnchor],
                [paste.centerYAnchor constraintEqualToAnchor:bar.centerYAnchor],
                [paste.heightAnchor constraintEqualToConstant:44]
            ]];
            field.inputAccessoryView = bar;
        }
    }];
    [alert addAction:[UIAlertAction actionWithTitle:@"Cancel" style:UIAlertActionStyleCancel
        handler:^(__unused UIAlertAction *action) { completion(nil, nil); }]];
    UITextField *field = alert.textFields.firstObject;
    [alert addAction:[UIAlertAction actionWithTitle:@"Review" style:UIAlertActionStyleDefault
        handler:^(__unused UIAlertAction *action) { completion(field.text, nil); }]];
    [root presentViewController:alert animated:!UIAccessibilityIsReduceMotionEnabled() completion:nil];
}

void bruhs_enter_link(UIViewController *root, ScanCompletion completion) {
    enterSecret(root, completion, @"Pairing link", @"Paste the link from Bruhs on your computer.",
                nil, UIKeyboardTypeURL);
}

void bruhs_enter_task_token(UIViewController *root, ScanCompletion completion) {
    enterSecret(root, completion, @"Access token", @"Enter the access token from your task host.",
                @"task-token", UIKeyboardTypeASCIICapable);
}

void bruhs_enter_relay_token(UIViewController *root, ScanCompletion completion) {
    enterSecret(root, completion, @"Relay token", @"Enter the token for your private relay.",
                @"relay-token", UIKeyboardTypeASCIICapable);
}
