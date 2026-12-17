use super::{PickedFile, Picker};
use bruhs_mobile_client::{ClientResult, Failure, FailureKind};
use bruhs_models::logic::attachments::MAX_FILE_BYTES;
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
    DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_foundation::{NSArray, NSDictionary, NSObject, NSObjectProtocol, NSURL};
use objc2_ui_kit::*;
use objc2_uniform_type_identifiers::UTTypeData;
use std::{fs::File, io::Read};

type PickResult = ClientResult<Option<PickedFile>>;
fn error(message: &str) -> Failure {
    Failure::new(FailureKind::Invalid, message)
}
pub fn text_scale() -> f32 {
    use bruhs_models::num::ToFloatLossy as _;
    (UIFontMetrics::defaultMetrics().scaledValueForValue(100.) / 100.).to_f32_lossy()
}

struct Selection {
    tx: async_channel::Sender<PickResult>,
}
define_class!(
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name = "BruhsFileSelection"]
    #[ivars=Selection]
    struct PickerDelegate;
    unsafe impl NSObjectProtocol for PickerDelegate {}
    unsafe impl UIDocumentPickerDelegate for PickerDelegate {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn selected_files(&self, _: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
            self.complete(
                urls.firstObject()
                    .map_or(Ok(None), |url| read_document(&url).map(Some)),
            );
        }
        #[unsafe(method(documentPickerWasCancelled:))]
        fn cancelled_files(&self, _: &UIDocumentPickerViewController) {
            self.complete(Ok(None));
        }
    }
    unsafe impl UINavigationControllerDelegate for PickerDelegate {}
    unsafe impl UIImagePickerControllerDelegate for PickerDelegate {
        #[unsafe(method(imagePickerController:didFinishPickingMediaWithInfo:))]
        unsafe fn selected_photo(
            &self,
            picker: &UIImagePickerController,
            info: &NSDictionary<UIImagePickerControllerInfoKey, AnyObject>,
        ) {
            // SAFETY: UIKit supplies the immutable dictionary key for the original UIImage.
            let file = info
                .objectForKey(unsafe { UIImagePickerControllerOriginalImage })
                .and_then(|image| image.downcast::<UIImage>().ok())
                .and_then(|image| image.jpeg_representation(0.9))
                .filter(|data| u64::try_from(data.len()).is_ok_and(|n| n <= MAX_FILE_BYTES))
                .map(|data| PickedFile {
                    name: "photo.jpg".into(),
                    bytes: data.to_vec(),
                });
            picker.dismissViewControllerAnimated_completion(true, None);
            self.complete(
                file.map(Some)
                    .ok_or_else(|| error("The image could not be read within the 50 MiB limit.")),
            );
        }
        #[unsafe(method(imagePickerControllerDidCancel:))]
        fn cancelled_photo(&self, picker: &UIImagePickerController) {
            picker.dismissViewControllerAnimated_completion(true, None);
            self.complete(Ok(None));
        }
    }
);
impl PickerDelegate {
    fn complete(&self, result: PickResult) {
        let _ = self.ivars().tx.try_send(result);
    }
}
fn read_document(url: &NSURL) -> ClientResult<PickedFile> {
    // SAFETY: iOS supplied this URL through the document picker. Every successful
    // security-scope acquisition is balanced before returning.
    let scoped = unsafe { url.startAccessingSecurityScopedResource() };
    let result = (|| {
        let path = url
            .path()
            .filter(|_| url.isFileURL())
            .ok_or_else(|| error("The picker returned an unreadable file."))?
            .to_string();
        let path = std::path::Path::new(&path);
        let file = File::open(path).map_err(|_| error("The selected file could not be opened."))?;
        if file.metadata().is_ok_and(|m| m.len() > MAX_FILE_BYTES) {
            return Err(error("Files can be up to 50 MiB."));
        }
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| error("The selected file could not be read."))?;
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_FILE_BYTES {
            return Err(error("Files can be up to 50 MiB."));
        }
        Ok(PickedFile {
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            bytes,
        })
    })();
    if scoped {
        // SAFETY: balances the successful start above on the same URL.
        unsafe {
            url.stopAccessingSecurityScopedResource();
        }
    }
    result
}
fn presenter(mtm: MainThreadMarker) -> ClientResult<Retained<UIViewController>> {
    let root = UIApplication::sharedApplication(mtm)
        .connectedScenes()
        .iter()
        .find_map(|scene| {
            scene
                .downcast::<UIWindowScene>()
                .ok()?
                .keyWindow()?
                .rootViewController()
        })
        .ok_or_else(|| error("The active window is unavailable."))?;
    if root.presentedViewController().is_some() {
        return Err(error("Finish the open picker first."));
    }
    Ok(root)
}

pub async fn pick_file(kind: Picker) -> PickResult {
    let mtm =
        MainThreadMarker::new().ok_or_else(|| error("The picker requires the active window."))?;
    let root = presenter(mtm)?;
    let (tx, rx) = async_channel::bounded(1);
    let allocated = PickerDelegate::alloc(mtm).set_ivars(Selection { tx });
    // SAFETY: allocated is an initialized-ivars NSObject subclass.
    let delegate: Retained<PickerDelegate> = unsafe { msg_send![super(allocated), init] };
    let sheet = match kind {
        Picker::Document => {
            // SAFETY: this framework constant is a retained system content type.
            let types = NSArray::from_slice(&[unsafe { UTTypeData }]);
            let picker = UIDocumentPickerViewController::initForOpeningContentTypes_asCopy(
                UIDocumentPickerViewController::alloc(mtm),
                &types,
                false,
            );
            picker.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            picker.into_super()
        }
        Picker::Photo => {
            #[expect(deprecated, reason = "The attachment picker supports iOS 15")]
            let source = UIImagePickerControllerSourceType::PhotoLibrary;
            if !UIImagePickerController::isSourceTypeAvailable(source, mtm) {
                return Err(error("The photo library is unavailable on this device."));
            }
            let picker = UIImagePickerController::new(mtm);
            picker.setSourceType(source);
            // SAFETY: our delegate implements both required protocols and is retained until dismissal.
            unsafe {
                picker.setDelegate(Some(&delegate));
            }
            picker.into_super().into_super()
        }
    };
    sheet.setModalInPresentation(true);
    root.presentViewController_animated_completion(&sheet, true, None);
    let result = rx
        .recv()
        .await
        .map_err(|_| error("The picker was interrupted."))?;
    drop(delegate);
    result
}

type ScanCompletion =
    block2::DynBlock<dyn Fn(*const objc2_foundation::NSString, *const objc2_foundation::NSString)>;
unsafe extern "C" {
    fn bruhs_scan(root: &UIViewController, completion: &ScanCompletion);
    fn bruhs_enter_task_token(root: &UIViewController, completion: &ScanCompletion);
    fn bruhs_enter_relay_token(root: &UIViewController, completion: &ScanCompletion);
    fn bruhs_enter_link(root: &UIViewController, completion: &ScanCompletion);
}

pub enum PairingInput {
    Scan,
    Paste,
    TaskToken,
    RelayToken,
}

/// Only presentation needs the main thread. The receiver holds no UIKit objects.
pub struct PendingPairing(async_channel::Receiver<ClientResult<Option<String>>>);

impl PendingPairing {
    /// Only call from a worker after the main thread has presented the sheet.
    pub fn wait(self) -> ClientResult<Option<String>> {
        if MainThreadMarker::new().is_some() {
            return Err(error("Waiting for input would block the active window."));
        }
        self.0
            .recv_blocking()
            .map_err(|_| error("Pairing was interrupted. Try again."))?
    }

    async fn receive(self) -> ClientResult<Option<String>> {
        self.0
            .recv()
            .await
            .map_err(|_| error("Pairing was interrupted. Try again."))?
    }
}

pub async fn scan_pairing_code() -> ClientResult<Option<String>> {
    start_pairing_input(PairingInput::Scan)?.receive().await
}

pub async fn enter_pairing_link() -> ClientResult<Option<String>> {
    start_pairing_input(PairingInput::Paste)?.receive().await
}

pub fn start_pairing_input(kind: PairingInput) -> ClientResult<PendingPairing> {
    use objc2_foundation::NSString;
    let present = match kind {
        PairingInput::Scan => bruhs_scan,
        PairingInput::Paste => bruhs_enter_link,
        PairingInput::TaskToken => bruhs_enter_task_token,
        PairingInput::RelayToken => bruhs_enter_relay_token,
    };
    let mtm = MainThreadMarker::new().ok_or_else(|| error("Open Bruhs to pair."))?;
    let root = presenter(mtm)?;
    let (tx, rx) = async_channel::bounded(1);
    let completion =
        block2::RcBlock::new(move |code: *const NSString, failure: *const NSString| {
            // SAFETY: the input controller keeps both nullable strings alive through this callback.
            let result = unsafe {
                match failure.as_ref() {
                    Some(message) => Err(error(&message.to_string())),
                    None => Ok(code.as_ref().map(ToString::to_string)),
                }
            };
            let _ = tx.try_send(result);
        });
    // SAFETY: presentation runs on the main thread. UIKit copies the block until dismissal.
    unsafe { present(&root, &completion) };
    drop(completion);
    Ok(PendingPairing(rx))
}
