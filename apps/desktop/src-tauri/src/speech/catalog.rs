use std::path::{Path, PathBuf};

pub(crate) struct Model {
    pub id: &'static str,
    pub name: &'static str,
    pub file: &'static str,
    pub url: &'static str,
    pub bytes: u32,
    pub sha256: &'static str,
}

impl Model {
    pub(crate) fn path(&self, root: &Path) -> PathBuf {
        root.join(self.file)
    }

    pub(crate) fn installed(&self, root: &Path) -> bool {
        self.path(root)
            .metadata()
            .is_ok_and(|file| file.is_file() && file.len() == u64::from(self.bytes))
    }
}

pub(crate) const MODELS: &[Model] = &[
    Model {
        id: "cohere-transcribe-2.0-nano",
        name: "Cohere Transcribe 2 Nano",
        file: "cohere-transcribe-2.0-nano-Q8_0.gguf",
        url: "https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf/resolve/e964315c3683c5c767418452ccce0819f455ac11/cohere-transcribe-2.0-nano-Q8_0.gguf",
        bytes: 527_797_280,
        sha256: "2afb16bce03e75f2c25aefc3dbc0eaba8734a98a6ddb3bba50147d6b6fcbcd89",
    },
    Model {
        id: "base",
        name: "Whisper Base",
        file: "ggml-base.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-base.bin",
        bytes: 147_951_465,
        sha256: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
    },
    Model {
        id: "tiny",
        name: "Whisper Tiny",
        file: "ggml-tiny.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-tiny.bin",
        bytes: 77_691_713,
        sha256: "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21",
    },
    Model {
        id: "small",
        name: "Whisper Small",
        file: "ggml-small.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small.bin",
        bytes: 487_601_967,
        sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
    },
    Model {
        id: "large-v3-turbo-q5_0",
        name: "Whisper Turbo · Q5",
        file: "ggml-large-v3-turbo-q5_0.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo-q5_0.bin",
        bytes: 574_041_195,
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    },
];

pub(crate) fn find(id: &str) -> Result<&'static Model, &'static str> {
    MODELS
        .iter()
        .find(|model| model.id == id)
        .ok_or("Unknown speech model.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn catalog_paths_and_installed_checks_support_gguf_and_bin_models() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let nano = find("cohere-transcribe-2.0-nano").unwrap();
        let base = find("base").unwrap();

        assert_eq!(MODELS[0].id, nano.id);
        assert_eq!(
            nano.path(root),
            root.join("cohere-transcribe-2.0-nano-Q8_0.gguf")
        );
        assert_eq!(base.path(root), root.join("ggml-base.bin"));

        for model in [nano, base] {
            assert!(!model.installed(root));
            let file = fs::File::create(model.path(root)).unwrap();
            file.set_len(u64::from(model.bytes) - 1).unwrap();
            assert!(!model.installed(root));
            file.set_len(u64::from(model.bytes)).unwrap();
            assert!(model.installed(root));
        }
    }

    #[test]
    fn each_model_carries_its_own_https_huggingface_url_matching_its_file() {
        for model in MODELS {
            assert!(model.url.starts_with("https://huggingface.co/"));
            assert!(model.url.ends_with(&format!("/{}", model.file)));
        }
        assert_eq!(
            find("cohere-transcribe-2.0-nano").unwrap().url,
            "https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf/resolve/e964315c3683c5c767418452ccce0819f455ac11/cohere-transcribe-2.0-nano-Q8_0.gguf"
        );
        for id in ["base", "tiny", "small", "large-v3-turbo-q5_0"] {
            let model = find(id).unwrap();
            assert_eq!(model.file, format!("ggml-{id}.bin"));
            assert_eq!(
                model.url,
                format!(
                    "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-{id}.bin"
                )
            );
        }
    }
}
