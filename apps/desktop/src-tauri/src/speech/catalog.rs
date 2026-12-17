use std::path::{Path, PathBuf};

pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    pub bytes: u32,
    pub sha256: &'static str,
}

impl Model {
    pub fn path(&self, root: &Path) -> PathBuf {
        root.join(format!("ggml-{}.bin", self.id))
    }

    pub fn installed(&self, root: &Path) -> bool {
        self.path(root)
            .metadata()
            .is_ok_and(|file| file.is_file() && file.len() == u64::from(self.bytes))
    }
}

pub const MODELS: &[Model] = &[
    Model {
        id: "base",
        name: "Whisper Base",
        bytes: 147_951_465,
        sha256: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
    },
    Model {
        id: "tiny",
        name: "Whisper Tiny",
        bytes: 77_691_713,
        sha256: "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21",
    },
    Model {
        id: "small",
        name: "Whisper Small",
        bytes: 487_601_967,
        sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
    },
    Model {
        id: "large-v3-turbo-q5_0",
        name: "Whisper Turbo · Q5",
        bytes: 574_041_195,
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    },
];

pub fn find(id: &str) -> Result<&'static Model, &'static str> {
    MODELS
        .iter()
        .find(|model| model.id == id)
        .ok_or("Unknown speech model.")
}
