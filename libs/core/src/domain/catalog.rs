use super::resources::Resources;

const GIB: i64 = 1024;

pub struct CatalogEntry {
    pub category: Category,
    pub title: &'static str,
    pub summary: &'static str,
    pub keywords: &'static [&'static str],
    pub offer: Offer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Data,
    Storage,
    Applications,
    Messaging,
    Ai,
    Security,
}

pub enum Offer {
    Database {
        suggested_name: &'static str,
        sizes: Sizes,
        fields: &'static [ChoiceField],
    },
    Soon(&'static str),
    OnRequest(&'static str),
}

pub struct Sizes {
    pub small: Resources,
    pub medium: Resources,
    pub large: Resources,
}

pub struct ChoiceField {
    pub path: &'static str,
    pub label: &'static str,
    pub initial: &'static str,
    /// Value, then label
    pub options: &'static [(&'static str, &'static str)],
}

const fn size(cores: i64, memory_gib: i64, storage_gib: i64) -> Resources {
    Resources {
        cpu_millicores: cores * 1000,
        memory_mib: memory_gib * GIB,
        storage_mib: storage_gib * GIB,
    }
}

const fn entry(
    category: Category,
    title: &'static str,
    summary: &'static str,
    keywords: &'static [&'static str],
    offer: Offer,
) -> CatalogEntry {
    CatalogEntry {
        category,
        title,
        summary,
        keywords,
        offer,
    }
}

// The backup setting comes with the operator that makes backups: until then the catalog must not offer it.
pub static CATALOG: [CatalogEntry; 12] = [
    entry(
        Category::Data,
        "Base de données",
        "PostgreSQL 17 ou 18",
        &["sql", "postgres", "table"],
        Offer::Database {
            suggested_name: "commandes-db",
            sizes: Sizes {
                small: size(1, 2, 20),
                medium: size(2, 4, 50),
                large: size(4, 16, 200),
            },
            fields: &[ChoiceField {
                path: "/version",
                label: "Version",
                initial: "18",
                options: &[("18", "PostgreSQL 18"), ("17", "PostgreSQL 17")],
            }],
        },
    ),
    entry(
        Category::Applications,
        "Application",
        "Ton code en ligne, avec son adresse",
        &[
            "site",
            "web",
            "api",
            "conteneur",
            "docker",
            "image",
            "déployer",
        ],
        Offer::Soon("application"),
    ),
    entry(
        Category::Storage,
        "Stockage de fichiers",
        "Images, documents, exports",
        &["s3", "bucket", "objet", "fichier"],
        Offer::Soon("file_storage"),
    ),
    entry(
        Category::Data,
        "Cache",
        "Données rapides et temporaires",
        &["redis", "valkey", "mémoire", "session", "rapide"],
        Offer::Soon("cache"),
    ),
    entry(
        Category::Data,
        "Moteur de recherche",
        "Recherche dans tes textes",
        &["elasticsearch", "opensearch", "texte", "index"],
        Offer::Soon("search"),
    ),
    entry(
        Category::Applications,
        "Tâche planifiée",
        "Un programme lancé à heure fixe",
        &["cron", "job", "batch", "planifier", "heure"],
        Offer::Soon("cron"),
    ),
    entry(
        Category::Storage,
        "Registre d'images",
        "Les images de tes applications",
        &["docker", "harbor", "conteneur", "oci", "image"],
        Offer::Soon("registry"),
    ),
    entry(
        Category::Messaging,
        "File de messages",
        "Fait communiquer tes applications",
        &["nats", "rabbitmq", "message", "envoyer", "asynchrone"],
        Offer::Soon("queue"),
    ),
    entry(
        Category::Messaging,
        "Flux d'événements",
        "De gros volumes, relus à volonté",
        &["kafka", "iggy", "streaming", "événement"],
        Offer::Soon("stream"),
    ),
    entry(
        Category::Security,
        "Secrets",
        "Clés et mots de passe, chiffrés",
        &["vault", "coffre", "mot de passe", "clé", "token"],
        Offer::Soon("secrets"),
    ),
    entry(
        Category::Ai,
        "Modèle IA",
        "Un modèle privé sur tes GPU",
        &["gpu", "llm", "vllm", "mistral", "qwen", "inference"],
        Offer::OnRequest("model"),
    ),
    entry(
        Category::Ai,
        "Agent IA",
        "Exécute des tâches, avec ses propres droits",
        &["matos", "agent", "automatiser", "llm"],
        Offer::OnRequest("agent"),
    ),
];
