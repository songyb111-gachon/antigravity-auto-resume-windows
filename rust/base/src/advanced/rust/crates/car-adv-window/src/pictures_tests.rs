use super::*;
use car_platform::ui::{Drawing, png::Picture};
use std::time::Instant;

/// A folder of the test's own, gone with it.
pub struct Folder(pub PathBuf);
impl Folder {
    pub fn new(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("car-pictures-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
    pub fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let file = self.0.join(name);
        std::fs::write(&file, bytes).unwrap();
        file
    }
    pub fn picture(&self, name: &str) -> PathBuf {
        let file = self.0.join(name);
        let drawing = Drawing::new().unwrap();
        let picture = Picture::of(80, 40, [10, 20, 30, 255]);
        drawing.write_png(&file, &picture, 96.).unwrap();
        file
    }
    fn names(&self) -> Vec<String> {
        let all = std::fs::read_dir(&self.0).unwrap();
        let mut all: Vec<_> = all
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        all.sort();
        all
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// A clipboard of the test's own: the real one is never opened.
#[derive(Default)]
pub struct Clip {
    pub files: Option<Vec<PathBuf>>,
    pub picture: Option<Vec<u8>>,
}
impl Pictures for Clip {
    fn files(&mut self) -> Option<Vec<PathBuf>> {
        self.files.clone()
    }
    fn save(&mut self, to: &Path) -> bool {
        self.picture
            .as_ref()
            .is_some_and(|bytes| std::fs::write(to, bytes).is_ok())
    }
}
const GIF: &[u8] = b"GIF89a, as far as the kind goes";

#[test]
fn a_paste_is_a_file_of_ours_until_the_editor_is_gone() {
    let folder = Folder::new("paste");
    let mut shelf = Shelf::at(folder.0.clone());
    shelf.clip = Box::new(Clip::default());
    assert_eq!(shelf.paste(), None, "words are pasted as ever");
    shelf.clip = Box::new(Clip {
        picture: Some(GIF.into()),
        ..Default::default()
    });
    let [one, two] = [0, 1].map(|_| shelf.paste().unwrap().remove(0));
    assert_ne!(one, two);
    assert_eq!(problem(&one, 1 << 20), None);
    let own = folder.file("mine.gif", GIF);
    drop(shelf);
    assert_eq!(folder.names(), ["mine.gif"]);
    assert!(own.exists());
}
#[test]
fn files_copied_in_explorer_are_pasted_where_the_first_is_a_picture() {
    let folder = Folder::new("copied");
    let (gif, words) = (folder.file("a.txt", GIF), folder.file("b.png", b"words"));
    let mut shelf = Shelf::at(folder.0.clone());
    for (files, pasted) in [
        (vec![gif.clone(), words.clone()], true),
        (vec![words, gif], false),
        (vec![], false),
    ] {
        shelf.clip = Box::new(Clip {
            files: Some(files.clone()),
            picture: Some(GIF.into()),
        });
        assert_eq!(shelf.paste(), pasted.then_some(files));
    }
    drop(shelf);
    assert_eq!(folder.names(), ["a.txt", "b.png"]);
}
#[test]
fn only_what_an_older_paste_left_behind_is_swept() {
    let folder = Folder::new("sweep");
    let old = SystemTime::now() - DAY - Duration::from_secs(60);
    for (name, aged) in [
        ("codex-auto-resume-paste-1.png", true),
        ("codex-auto-resume-paste-2.png", false),
        ("another.png", true),
    ] {
        let file = folder.file(name, GIF);
        if aged {
            let open = File::options().write(true).open(file).unwrap();
            open.set_modified(old).unwrap();
        }
    }
    Shelf::at(folder.0.clone()).sweep();
    assert_eq!(
        folder.names(),
        ["another.png", "codex-auto-resume-paste-2.png"]
    );
    Shelf::at(folder.0.join("nowhere")).sweep();
}
#[test]
fn each_file_is_looked_at_and_never_its_name() {
    let folder = Folder::new("problem");
    let gif = folder.file("picture.txt", GIF);
    assert_eq!(problem(&gif, GIF.len() as u64), None);
    assert_eq!(
        problem(&gif, GIF.len() as u64 - 1),
        Some("refused.image_too_large")
    );
    for file in [
        folder.file("words.png", b"words"),
        folder.file("empty.png", b""),
        folder.0.join("nowhere.png"),
        folder.0.clone(),
        PathBuf::from("\0"),
    ] {
        assert_eq!(problem(&file, 1 << 20), Some("refused.image_refused"));
    }
}
/// Turns until every picture was looked at.
pub fn settle(shelf: &mut Shelf, images: &mut [Image]) {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        shelf.turn(images, 1 << 20, 64);
        if images.iter().all(|i| matches!(i.small, Small::Made(_))) {
            return;
        }
        assert!(Instant::now() < end, "the pictures are not made");
        std::thread::sleep(Duration::from_millis(5));
    }
}
#[test]
fn small_pictures_come_later_and_a_bad_file_has_none() {
    let folder = Folder::new("small");
    let good = folder.picture("good.png");
    let whole = std::fs::read(&good).unwrap();
    let files = [
        folder.file("cut.png", &whole[..whole.len() / 2]),
        folder.file("head.png", &whole[..8]),
        good,
        folder.0.join("gone.png"),
    ];
    let mut images: Vec<_> = files.iter().map(|f| Image::new_file(f).unwrap()).collect();
    images.push(Image::kept(&crate::tests::map(r#"{"id":"copy"}"#)).unwrap());
    let mut shelf = Shelf::at(folder.0.clone());
    settle(&mut shelf, &mut images);
    let sizes: Vec<_> = images.iter().map(|i| i.small().map(|s| s.size())).collect();
    assert_eq!(sizes[1..], [None, Some((64, 32)), None, None]);
    // One that was taken away meanwhile is nobody's.
    let mut late = vec![Image::new_file(&files[2]).unwrap()];
    shelf.turn(&mut late, 1 << 20, 64);
    late.clear();
    std::thread::sleep(Duration::from_millis(50));
    shelf.turn(&mut late, 1 << 20, 64);
}
