//! Bruno's dynamic variables (`{{$randomInt}}`, `{{$guid}}`, …): the
//! `mockDataFunctions` of `@usebruno/common`, with the same names and value
//! formats. Bruno draws its values from faker's English locale; these
//! generators draw from shorter English word lists of the same kind, so a
//! value has the shape faker gives it, not faker's exact vocabulary.
use rand::seq::SliceRandom;
use rand::Rng;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Every dynamic variable, without its `$`, in Bruno's order.
pub const NAMES: &[&str] = &[
    "guid",
    "timestamp",
    "isoTimestamp",
    "randomUUID",
    "randomNanoId",
    "randomAlphaNumeric",
    "randomBoolean",
    "randomInt",
    "randomColor",
    "randomHexColor",
    "randomAbbreviation",
    "randomIP",
    "randomIPV4",
    "randomIPV6",
    "randomMACAddress",
    "randomPassword",
    "randomLocale",
    "randomUserAgent",
    "randomProtocol",
    "randomSemver",
    "randomFirstName",
    "randomLastName",
    "randomFullName",
    "randomNamePrefix",
    "randomNameSuffix",
    "randomJobArea",
    "randomJobDescriptor",
    "randomJobTitle",
    "randomJobType",
    "randomPhoneNumber",
    "randomPhoneNumberExt",
    "randomCity",
    "randomStreetName",
    "randomStreetAddress",
    "randomCountry",
    "randomCountryCode",
    "randomLatitude",
    "randomLongitude",
    "randomAvatarImage",
    "randomImageUrl",
    "randomAbstractImage",
    "randomAnimalsImage",
    "randomBusinessImage",
    "randomCatsImage",
    "randomCityImage",
    "randomFoodImage",
    "randomNightlifeImage",
    "randomFashionImage",
    "randomPeopleImage",
    "randomNatureImage",
    "randomSportsImage",
    "randomTransportImage",
    "randomImageDataUri",
    "randomBankAccount",
    "randomBankAccountName",
    "randomCreditCardMask",
    "randomBankAccountBic",
    "randomBankAccountIban",
    "randomTransactionType",
    "randomCurrencyCode",
    "randomCurrencyName",
    "randomCurrencySymbol",
    "randomBitcoin",
    "randomCompanyName",
    "randomCompanySuffix",
    "randomBs",
    "randomBsAdjective",
    "randomBsBuzz",
    "randomBsNoun",
    "randomCatchPhrase",
    "randomCatchPhraseAdjective",
    "randomCatchPhraseDescriptor",
    "randomCatchPhraseNoun",
    "randomDatabaseColumn",
    "randomDatabaseType",
    "randomDatabaseCollation",
    "randomDatabaseEngine",
    "randomDateFuture",
    "randomDatePast",
    "randomDateRecent",
    "randomWeekday",
    "randomMonth",
    "randomDomainName",
    "randomDomainSuffix",
    "randomDomainWord",
    "randomEmail",
    "randomExampleEmail",
    "randomUserName",
    "randomUrl",
    "randomFileName",
    "randomFileType",
    "randomFileExt",
    "randomCommonFileName",
    "randomCommonFileType",
    "randomCommonFileExt",
    "randomFilePath",
    "randomDirectoryPath",
    "randomMimeType",
    "randomPrice",
    "randomProduct",
    "randomProductAdjective",
    "randomProductMaterial",
    "randomProductName",
    "randomDepartment",
    "randomNoun",
    "randomVerb",
    "randomIngverb",
    "randomAdjective",
    "randomWord",
    "randomWords",
    "randomPhrase",
    "randomLoremWord",
    "randomLoremWords",
    "randomLoremSentence",
    "randomLoremSentences",
    "randomLoremParagraph",
    "randomLoremParagraphs",
    "randomLoremText",
    "randomLoremSlug",
    "randomLoremLines",
];

/// Whether `name` (without its `$`) is a dynamic variable.
pub fn is_dynamic(name: &str) -> bool {
    NAMES.contains(&name)
}

/// Bruno's `timeBasedDynamicVars`: these give the current time, the others
/// a random value.
pub fn is_time_based(name: &str) -> bool {
    matches!(name, "timestamp" | "isoTimestamp")
}

/// The dynamic name a placeholder holds, as Bruno's `/\{\{\$(\w+)\}\}/`
/// matches it: `$` and word characters only, no spaces.
pub fn placeholder_name(key: &str) -> Option<&str> {
    let name = key.strip_prefix('$')?;
    (!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .then_some(name)
}

const FIRST: &[&str] = &[
    "Ada", "Alex", "Amara", "Andre", "Ava", "Bianca", "Brennan", "Caleb", "Camila", "Dario",
    "Delia", "Elena", "Emmett", "Fatima", "Felix", "Grace", "Hugo", "Imani", "Iris", "Jalen",
    "Jonas", "Kai", "Keiko", "Lena", "Luca", "Maya", "Milo", "Nadia", "Noah", "Olive", "Omar",
    "Priya", "Quinn", "Rosa", "Ruben", "Sana", "Theo", "Uma", "Vera", "Wes", "Yara", "Zane",
];
const LAST: &[&str] = &[
    "Abbott",
    "Barton",
    "Bergstrom",
    "Carroll",
    "Dach",
    "Ernser",
    "Feeney",
    "Gibson",
    "Hahn",
    "Hermann",
    "Jacobs",
    "Kessler",
    "Kuhn",
    "Larson",
    "Mills",
    "Nolan",
    "Okuneva",
    "Parker",
    "Quigley",
    "Reilly",
    "Schmidt",
    "Stokes",
    "Torphy",
    "Ullrich",
    "Veum",
    "Walker",
    "Wolff",
    "Yost",
    "Zieme",
];
const PREFIX: &[&str] = &["Mr.", "Mrs.", "Ms.", "Miss", "Dr."];
const SUFFIX: &[&str] = &[
    "Jr.", "Sr.", "I", "II", "III", "IV", "V", "MD", "DDS", "PhD", "DVM",
];
const JOB_AREA: &[&str] = &[
    "Solutions",
    "Program",
    "Brand",
    "Security",
    "Research",
    "Marketing",
    "Directives",
    "Implementation",
    "Integration",
    "Functionality",
    "Response",
    "Paradigm",
    "Tactics",
    "Identity",
    "Markets",
    "Group",
    "Division",
    "Applications",
    "Optimization",
    "Operations",
    "Infrastructure",
    "Intranet",
    "Communications",
    "Web",
    "Branding",
    "Quality",
    "Assurance",
    "Mobility",
    "Accounts",
    "Data",
    "Creative",
    "Configuration",
    "Interactions",
    "Factors",
    "Usability",
    "Metrics",
];
const JOB_DESCRIPTOR: &[&str] = &[
    "Lead",
    "Senior",
    "Direct",
    "Corporate",
    "Dynamic",
    "Future",
    "Product",
    "National",
    "Regional",
    "District",
    "Central",
    "Global",
    "Customer",
    "Investor",
    "International",
    "Legacy",
    "Forward",
    "Internal",
    "Human",
    "Chief",
    "Principal",
];
const JOB_TYPE: &[&str] = &[
    "Supervisor",
    "Associate",
    "Executive",
    "Liaison",
    "Officer",
    "Manager",
    "Engineer",
    "Specialist",
    "Director",
    "Coordinator",
    "Administrator",
    "Architect",
    "Analyst",
    "Designer",
    "Planner",
    "Orchestrator",
    "Technician",
    "Developer",
    "Producer",
    "Consultant",
    "Assistant",
    "Facilitator",
    "Agent",
    "Representative",
    "Strategist",
];
const CITY: &[&str] = &[
    "Lake Ernser",
    "North Destiny",
    "Port Kallie",
    "East Lavonne",
    "South Cassie",
    "West Jacobsfort",
    "New Hahnberg",
    "Fort Larson",
    "Millsfield",
    "Parkerview",
    "Nolanton",
    "Gibsonport",
    "Reillyburgh",
    "Kesslerhaven",
    "Walkerstad",
];
const STREET_SUFFIX: &[&str] = &[
    "Avenue",
    "Street",
    "Road",
    "Lane",
    "Drive",
    "Way",
    "Court",
    "Place",
    "Boulevard",
    "Terrace",
    "Parkway",
    "Crossing",
    "Square",
    "Hill",
    "Ridge",
];
/// (name, ISO 3166 alpha-2 code)
const COUNTRY: &[(&str, &str)] = &[
    ("Argentina", "AR"),
    ("Australia", "AU"),
    ("Brazil", "BR"),
    ("Canada", "CA"),
    ("China", "CN"),
    ("Denmark", "DK"),
    ("Egypt", "EG"),
    ("Finland", "FI"),
    ("France", "FR"),
    ("Germany", "DE"),
    ("Ghana", "GH"),
    ("India", "IN"),
    ("Indonesia", "ID"),
    ("Ireland", "IE"),
    ("Italy", "IT"),
    ("Japan", "JP"),
    ("Kenya", "KE"),
    ("Mexico", "MX"),
    ("Netherlands", "NL"),
    ("New Zealand", "NZ"),
    ("Nigeria", "NG"),
    ("Norway", "NO"),
    ("Peru", "PE"),
    ("Poland", "PL"),
    ("Portugal", "PT"),
    ("South Korea", "KR"),
    ("Spain", "ES"),
    ("Sweden", "SE"),
    ("Switzerland", "CH"),
    ("Thailand", "TH"),
    ("Turkey", "TR"),
    ("United Kingdom", "GB"),
    ("United States of America", "US"),
    ("Vietnam", "VN"),
];
const COLOR: &[&str] = &[
    "red",
    "green",
    "blue",
    "yellow",
    "purple",
    "mint green",
    "teal",
    "white",
    "black",
    "orange",
    "pink",
    "grey",
    "maroon",
    "violet",
    "turquoise",
    "tan",
    "sky blue",
    "salmon",
    "plum",
    "orchid",
    "olive",
    "magenta",
    "lime",
    "ivory",
    "indigo",
    "gold",
    "fuchsia",
    "cyan",
    "azure",
    "lavender",
    "silver",
];
const ABBREVIATION: &[&str] = &[
    "ADP", "AGP", "AI", "CSS", "EXE", "FTP", "GB", "HDD", "HEX", "HTTP", "IB", "IP", "JBOD",
    "JSON", "OCR", "PCI", "PNG", "RAM", "RSS", "SAS", "SCSI", "SDD", "SMS", "SMTP", "SQL", "SSD",
    "SSL", "TCP", "THX", "TLS", "UDP", "USB", "UTF8", "VGA", "XML", "XSS",
];
const HACKER_ADJECTIVE: &[&str] = &[
    "auxiliary",
    "primary",
    "back-end",
    "digital",
    "open-source",
    "virtual",
    "cross-platform",
    "redundant",
    "online",
    "haptic",
    "multi-byte",
    "bluetooth",
    "wireless",
    "1080p",
    "neural",
    "optical",
    "solid state",
    "mobile",
];
const HACKER_NOUN: &[&str] = &[
    "driver",
    "protocol",
    "bandwidth",
    "panel",
    "microchip",
    "program",
    "port",
    "card",
    "array",
    "interface",
    "system",
    "sensor",
    "firewall",
    "hard drive",
    "pixel",
    "alarm",
    "feed",
    "monitor",
    "application",
    "transmitter",
    "bus",
    "circuit",
    "capacitor",
    "matrix",
];
const HACKER_VERB: &[&str] = &[
    "back up",
    "bypass",
    "hack",
    "override",
    "compress",
    "copy",
    "navigate",
    "index",
    "connect",
    "generate",
    "quantify",
    "calculate",
    "synthesize",
    "input",
    "transmit",
    "program",
    "reboot",
    "parse",
];
const HACKER_INGVERB: &[&str] = &[
    "backing up",
    "bypassing",
    "hacking",
    "overriding",
    "compressing",
    "copying",
    "navigating",
    "indexing",
    "connecting",
    "generating",
    "quantifying",
    "calculating",
    "synthesizing",
    "transmitting",
    "programming",
    "parsing",
];
const BUZZ_ADJECTIVE: &[&str] = &[
    "clicks-and-mortar",
    "value-added",
    "vertical",
    "proactive",
    "robust",
    "revolutionary",
    "scalable",
    "leading-edge",
    "innovative",
    "intuitive",
    "strategic",
    "e-business",
    "mission-critical",
    "sticky",
    "one-to-one",
    "24/7",
    "end-to-end",
    "global",
    "granular",
    "frictionless",
    "virtual",
    "viral",
    "dynamic",
    "best-of-breed",
    "killer",
    "magnetic",
];
const BUZZ_VERB: &[&str] = &[
    "implement",
    "utilize",
    "integrate",
    "streamline",
    "optimize",
    "evolve",
    "transform",
    "embrace",
    "enable",
    "orchestrate",
    "leverage",
    "reinvent",
    "aggregate",
    "architect",
    "enhance",
    "incentivize",
    "morph",
    "empower",
    "envisioneer",
    "monetize",
    "harness",
    "facilitate",
    "seize",
    "disintermediate",
    "synergize",
    "strategize",
    "deploy",
    "brand",
];
const BUZZ_NOUN: &[&str] = &[
    "synergies",
    "paradigms",
    "markets",
    "partnerships",
    "infrastructures",
    "platforms",
    "initiatives",
    "channels",
    "eyeballs",
    "communities",
    "ROI",
    "solutions",
    "action-items",
    "portals",
    "niches",
    "technologies",
    "content",
    "supply-chains",
    "convergence",
    "relationships",
    "architectures",
    "interfaces",
    "e-markets",
    "e-commerce",
    "systems",
    "bandwidth",
    "models",
    "mindshare",
    "deliverables",
    "users",
    "schemas",
    "networks",
];
const CATCH_ADJECTIVE: &[&str] = &[
    "Adaptive",
    "Advanced",
    "Ameliorated",
    "Assimilated",
    "Automated",
    "Balanced",
    "Business-focused",
    "Centralized",
    "Cloned",
    "Compatible",
    "Configurable",
    "Cross-group",
    "Customer-focused",
    "Decentralized",
    "Devolved",
    "Digitized",
    "Distributed",
    "Diverse",
    "Enhanced",
    "Ergonomic",
    "Exclusive",
    "Expanded",
    "Extended",
    "Face to face",
    "Focused",
    "Front-line",
    "Fully-configurable",
    "Grass-roots",
    "Horizontal",
    "Implemented",
    "Innovative",
    "Integrated",
    "Intuitive",
    "Inverse",
    "Managed",
    "Mandatory",
    "Monitored",
    "Multi-layered",
    "Open-architected",
    "Optimized",
    "Organic",
    "Organized",
    "Persevering",
    "Persistent",
    "Polarized",
    "Proactive",
    "Profit-focused",
    "Programmable",
    "Progressive",
    "Quality-focused",
    "Re-engineered",
    "Realigned",
    "Reduced",
    "Reverse-engineered",
    "Robust",
    "Seamless",
    "Secured",
    "Self-enabling",
    "Sharable",
    "Streamlined",
    "Switchable",
    "Synchronised",
    "Synergistic",
    "Total",
    "Triple-buffered",
    "Universal",
    "Upgradable",
    "User-centric",
    "User-friendly",
    "Versatile",
    "Virtual",
    "Visionary",
];
const CATCH_DESCRIPTOR: &[&str] = &[
    "24 hour",
    "24/7",
    "3rd generation",
    "4th generation",
    "5th generation",
    "6th generation",
    "actuating",
    "analyzing",
    "asymmetric",
    "asynchronous",
    "attitude-oriented",
    "bifurcated",
    "bottom-line",
    "clear-thinking",
    "client-driven",
    "client-server",
    "coherent",
    "cohesive",
    "composite",
    "content-based",
    "context-sensitive",
    "contextually-based",
    "dedicated",
    "demand-driven",
    "didactic",
    "directional",
    "discrete",
    "disintermediate",
    "dynamic",
    "eco-centric",
    "empowering",
    "encompassing",
    "executive",
    "explicit",
    "exuding",
    "fault-tolerant",
    "fresh-thinking",
    "full-range",
    "global",
    "heuristic",
    "high-level",
    "holistic",
    "homogeneous",
    "hybrid",
    "impactful",
    "incremental",
    "intangible",
    "interactive",
    "intermediate",
    "leading edge",
    "local",
    "logistical",
    "maximized",
    "methodical",
    "mission-critical",
    "mobile",
    "modular",
    "motivating",
    "multimedia",
    "multi-state",
    "multi-tasking",
    "national",
    "neutral",
    "next generation",
    "non-volatile",
    "object-oriented",
    "optimal",
    "optimizing",
    "radical",
    "real-time",
    "reciprocal",
    "regional",
    "responsive",
    "scalable",
    "secondary",
    "stable",
    "static",
    "systematic",
    "systemic",
    "tangible",
    "tertiary",
    "transitional",
    "uniform",
    "upward-trending",
    "user-facing",
    "value-added",
    "web-enabled",
    "well-modulated",
    "zero administration",
    "zero defect",
    "zero tolerance",
];
const CATCH_NOUN: &[&str] = &[
    "ability",
    "access",
    "adapter",
    "algorithm",
    "alliance",
    "analyzer",
    "application",
    "approach",
    "architecture",
    "archive",
    "array",
    "attitude",
    "benchmark",
    "capability",
    "capacity",
    "challenge",
    "circuit",
    "collaboration",
    "complexity",
    "concept",
    "conglomeration",
    "contingency",
    "core",
    "customer loyalty",
    "database",
    "data-warehouse",
    "definition",
    "emulation",
    "encoding",
    "encryption",
    "extranet",
    "firmware",
    "flexibility",
    "focus group",
    "forecast",
    "frame",
    "framework",
    "function",
    "functionalities",
    "groupware",
    "hardware",
    "help-desk",
    "hierarchy",
    "hub",
    "implementation",
    "info-mediaries",
    "infrastructure",
    "initiative",
    "installation",
    "instruction set",
    "interface",
    "internet solution",
    "intranet",
    "knowledge user",
    "leverage",
    "local area network",
    "matrices",
    "methodology",
    "middleware",
    "migration",
    "model",
    "moderator",
    "monitoring",
    "moratorium",
    "neural-net",
    "open architecture",
    "orchestration",
    "paradigm",
    "parallelism",
    "policy",
    "portal",
    "pricing structure",
    "process improvement",
    "product",
    "productivity",
    "project",
    "projection",
    "protocol",
    "service-desk",
    "software",
    "solution",
    "standardization",
    "strategy",
    "structure",
    "success",
    "superstructure",
    "support",
    "synergy",
    "system engine",
    "task-force",
    "throughput",
    "time-frame",
    "toolset",
    "utilisation",
    "website",
    "workforce",
];
const COMPANY_SUFFIX: &[&str] = &["Inc", "and Sons", "LLC", "Group"];
const DB_COLUMN: &[&str] = &[
    "id",
    "title",
    "name",
    "email",
    "phone",
    "token",
    "group",
    "category",
    "password",
    "comment",
    "avatar",
    "status",
    "createdAt",
    "updatedAt",
];
const DB_TYPE: &[&str] = &[
    "int",
    "varchar",
    "text",
    "date",
    "datetime",
    "tinyint",
    "time",
    "timestamp",
    "smallint",
    "mediumint",
    "bigint",
    "decimal",
    "float",
    "double",
    "real",
    "bit",
    "boolean",
    "serial",
    "blob",
    "binary",
    "enum",
    "set",
    "geometry",
    "point",
];
const DB_COLLATION: &[&str] = &[
    "utf8_unicode_ci",
    "utf8_general_ci",
    "utf8_bin",
    "ascii_bin",
    "ascii_general_ci",
    "cp1250_bin",
    "cp1250_general_ci",
];
const DB_ENGINE: &[&str] = &["InnoDB", "MyISAM", "MEMORY", "CSV", "BLACKHOLE", "ARCHIVE"];
const WEEKDAY: &[&str] = &[
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const MONTH: &[&str] = &[
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DOMAIN_SUFFIX: &[&str] = &["com", "biz", "info", "name", "net", "org"];
const DOMAIN_ADJECTIVE: &[&str] = &[
    "brave", "calm", "eager", "fair", "gentle", "glorious", "happy", "jolly", "kind", "lively",
    "nimble", "proud", "quick", "silly", "tidy", "witty", "zesty",
];
const DOMAIN_NOUN: &[&str] = &[
    "badger", "cable", "canal", "harbor", "lantern", "maple", "meadow", "otter", "pebble", "quail",
    "river", "summit", "thicket", "tundra", "willow", "yak",
];
const FREE_EMAIL: &[&str] = &["gmail.com", "yahoo.com", "hotmail.com"];
const EXAMPLE_EMAIL: &[&str] = &["example.com", "example.net", "example.org"];
/// (mime type, extension)
const MIME: &[(&str, &str)] = &[
    ("application/json", "json"),
    ("application/pdf", "pdf"),
    ("application/xml", "xml"),
    ("application/zip", "zip"),
    ("application/gzip", "gz"),
    ("application/msword", "doc"),
    ("application/vnd.ms-excel", "xls"),
    ("audio/mpeg", "mp3"),
    ("audio/wav", "wav"),
    ("audio/ogg", "oga"),
    ("image/png", "png"),
    ("image/jpeg", "jpeg"),
    ("image/gif", "gif"),
    ("image/svg+xml", "svg"),
    ("image/webp", "webp"),
    ("text/plain", "txt"),
    ("text/html", "html"),
    ("text/css", "css"),
    ("text/csv", "csv"),
    ("video/mp4", "mp4"),
    ("video/mpeg", "mpeg"),
    ("video/webm", "webm"),
];
const COMMON_EXT: &[&str] = &[
    "pdf", "mpeg", "wav", "png", "jpeg", "gif", "mp4", "mp2", "m1v", "m2v", "html", "txt",
];
const COMMON_TYPE: &[&str] = &["video", "audio", "image", "text", "application"];
const DIRECTORY: &[&str] = &[
    "/bin",
    "/boot",
    "/dev",
    "/etc",
    "/home/user",
    "/lib",
    "/media",
    "/mnt",
    "/opt",
    "/private",
    "/root",
    "/sbin",
    "/srv",
    "/tmp",
    "/usr",
    "/usr/bin",
    "/usr/include",
    "/usr/lib",
    "/usr/local",
    "/usr/local/bin",
    "/usr/local/src",
    "/usr/share",
    "/var",
    "/var/log",
    "/var/mail",
    "/var/tmp",
];
const PRODUCT: &[&str] = &[
    "Chair", "Car", "Computer", "Keyboard", "Mouse", "Bike", "Ball", "Gloves", "Pants", "Shirt",
    "Table", "Shoes", "Hat", "Towels", "Soap", "Tuna", "Chicken", "Fish", "Cheese", "Bacon",
    "Pizza", "Salad", "Sausages", "Chips",
];
const PRODUCT_ADJECTIVE: &[&str] = &[
    "Small",
    "Ergonomic",
    "Electronic",
    "Rustic",
    "Intelligent",
    "Gorgeous",
    "Incredible",
    "Elegant",
    "Fantastic",
    "Practical",
    "Modern",
    "Recycled",
    "Sleek",
    "Bespoke",
    "Awesome",
    "Generic",
    "Handcrafted",
    "Handmade",
    "Oriental",
    "Licensed",
    "Luxurious",
    "Refined",
    "Unbranded",
    "Tasty",
];
const PRODUCT_MATERIAL: &[&str] = &[
    "Steel", "Bronze", "Wooden", "Concrete", "Plastic", "Cotton", "Granite", "Rubber", "Metal",
    "Soft", "Fresh", "Frozen",
];
const DEPARTMENT: &[&str] = &[
    "Books",
    "Movies",
    "Music",
    "Games",
    "Electronics",
    "Computers",
    "Home",
    "Garden",
    "Tools",
    "Grocery",
    "Health",
    "Beauty",
    "Toys",
    "Kids",
    "Baby",
    "Clothing",
    "Shoes",
    "Jewelery",
    "Sports",
    "Outdoors",
    "Automotive",
    "Industrial",
];
const ACCOUNT_TYPE: &[&str] = &[
    "Checking",
    "Savings",
    "Money Market",
    "Investment",
    "Home Loan",
    "Credit Card",
    "Auto Loan",
    "Personal Loan",
];
const TRANSACTION: &[&str] = &["deposit", "withdrawal", "payment", "invoice"];
/// (code, name, symbol)
const CURRENCY: &[(&str, &str, &str)] = &[
    ("USD", "US Dollar", "$"),
    ("EUR", "Euro", "€"),
    ("GBP", "Pound Sterling", "£"),
    ("JPY", "Yen", "¥"),
    ("CNY", "Yuan Renminbi", "¥"),
    ("INR", "Indian Rupee", "₹"),
    ("KRW", "Won", "₩"),
    ("CHF", "Swiss Franc", "CHF"),
    ("CAD", "Canadian Dollar", "$"),
    ("AUD", "Australian Dollar", "$"),
    ("BRL", "Brazilian Real", "R$"),
    ("RUB", "Russian Ruble", "руб"),
    ("SEK", "Swedish Krona", "kr"),
    ("PLN", "Zloty", "zł"),
    ("TRY", "Turkish Lira", "TRY"),
];
const USER_AGENT: &[&str] = &[
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36",
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.1 Safari/605.1.15",
    "Mozilla/5.0 (X11; Linux x86_64; rv:121.0) Gecko/20100101 Firefox/121.0",
    "Mozilla/5.0 (iPhone; CPU iPhone OS 17_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.1 Mobile/15E148 Safari/604.1",
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/119.0.0.0 Safari/537.36 Edg/119.0.0.0",
    "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36",
];
const LOREM: &[&str] = &[
    "alias",
    "consequatur",
    "aut",
    "perferendis",
    "sit",
    "voluptatem",
    "accusantium",
    "doloremque",
    "aperiam",
    "eaque",
    "ipsa",
    "quae",
    "ab",
    "illo",
    "inventore",
    "veritatis",
    "et",
    "quasi",
    "architecto",
    "beatae",
    "vitae",
    "dicta",
    "sunt",
    "explicabo",
    "aspernatur",
    "odit",
    "fugit",
    "sed",
    "quia",
    "consequuntur",
    "magni",
    "dolores",
    "eos",
    "qui",
    "ratione",
    "sequi",
    "nesciunt",
    "neque",
    "dolorem",
    "ipsum",
    "quia",
    "dolor",
    "amet",
    "adipisci",
    "velit",
    "numquam",
    "eius",
    "modi",
    "tempora",
    "incidunt",
    "ut",
    "labore",
    "dolore",
    "magnam",
    "aliquam",
    "quaerat",
    "enim",
    "minima",
    "veniam",
    "quis",
    "nostrum",
    "exercitationem",
    "ullam",
    "corporis",
    "nemo",
    "ipsam",
    "voluptas",
    "suscipit",
    "laboriosam",
    "nisi",
    "aliquid",
    "ex",
    "ea",
    "commodi",
    "autem",
    "vel",
    "eum",
    "iure",
];

fn pick<T: Copy>(list: &[T]) -> T {
    *list
        .choose(&mut rand::thread_rng())
        .expect("word lists are not empty")
}

fn digits(n: usize) -> String {
    let mut rng = rand::thread_rng();
    (0..n)
        .map(|_| char::from(b'0' + rng.gen_range(0..10)))
        .collect()
}

fn chars_from(set: &[u8], n: usize) -> String {
    let mut rng = rand::thread_rng();
    (0..n)
        .map(|_| char::from(set[rng.gen_range(0..set.len())]))
        .collect()
}

const ALNUM: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

pub(crate) fn uuid() -> String {
    let mut bytes: [u8; 16] = rand::thread_rng().gen();
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// `Date.prototype.toISOString` of a time: `2026-12-18T09:30:15.042Z`.
pub fn iso_time(at: SystemTime) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = since.as_secs() as i64;
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60,
        since.subsec_millis()
    )
}

/// A JavaScript number's text for a value rounded to `places` decimals.
fn decimal(value: f64, places: i32) -> String {
    let factor = 10f64.powi(places);
    let rounded = (value * factor).round() / factor;
    let text = format!("{rounded:.*}", places as usize);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".into()
    } else {
        text.into()
    }
}

fn first_name() -> &'static str {
    pick(FIRST)
}

fn last_name() -> &'static str {
    pick(LAST)
}

fn street_name() -> String {
    format!("{} {}", last_name(), pick(STREET_SUFFIX))
}

fn ipv4() -> String {
    let b: [u8; 4] = rand::thread_rng().gen();
    format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3])
}

fn ipv6() -> String {
    let groups: [u16; 8] = rand::thread_rng().gen();
    groups
        .iter()
        .map(|g| format!("{g:04x}"))
        .collect::<Vec<_>>()
        .join(":")
}

fn domain_word() -> String {
    format!("{}-{}", pick(DOMAIN_ADJECTIVE), pick(DOMAIN_NOUN))
}

fn domain_name() -> String {
    format!("{}.{}", domain_word(), pick(DOMAIN_SUFFIX))
}

fn user_name() -> String {
    let (first, last) = (first_name(), last_name());
    match rand::thread_rng().gen_range(0..3) {
        0 => format!("{first}{}", rand::thread_rng().gen_range(1..100)),
        1 => format!("{first}.{last}"),
        _ => format!("{first}_{last}{}", rand::thread_rng().gen_range(1..100)),
    }
}

fn email(providers: &[&str]) -> String {
    let (first, last) = (first_name(), last_name());
    let local = match rand::thread_rng().gen_range(0..3) {
        0 => format!("{first}.{last}"),
        1 => format!("{first}_{last}"),
        _ => format!("{first}{}", rand::thread_rng().gen_range(1..100)),
    };
    format!("{local}@{}", pick(providers))
}

fn lorem_words(n: usize) -> String {
    (0..n).map(|_| pick(LOREM)).collect::<Vec<_>>().join(" ")
}

fn sentence() -> String {
    let words = lorem_words(rand::thread_rng().gen_range(3..=10));
    let mut chars = words.chars();
    let first = chars
        .next()
        .map(|c| c.to_ascii_uppercase())
        .unwrap_or_default();
    format!("{first}{}.", chars.as_str())
}

fn sentences(n: usize, join: &str) -> String {
    (0..n).map(|_| sentence()).collect::<Vec<_>>().join(join)
}

fn paragraph() -> String {
    sentences(3, " ")
}

fn image_size() -> (u32, u32) {
    let mut rng = rand::thread_rng();
    (rng.gen_range(1..=4) * 160, rng.gen_range(1..=4) * 120)
}

fn flickr(category: &str) -> String {
    let (w, h) = image_size();
    let lock = rand::thread_rng().gen_range(1..10_000);
    format!("https://loremflickr.com/{w}/{h}/{category}?lock={lock}")
}

fn iban() -> String {
    // (country, BBAN length): all-numeric BBANs.
    let (country, len) = pick(&[("DE", 18), ("ES", 20), ("PL", 24), ("PT", 21), ("BE", 12)]);
    let bban = digits(len);
    // ISO 7064 mod 97-10 over BBAN + country letters + "00".
    let mut rearranged = bban.clone();
    for c in country.chars() {
        rearranged.push_str(&(c as u32 - 'A' as u32 + 10).to_string());
    }
    rearranged.push_str("00");
    let remainder = rearranged
        .bytes()
        .fold(0u32, |acc, b| (acc * 10 + u32::from(b - b'0')) % 97);
    format!("{country}{:02}{bban}", 98 - remainder)
}

fn hex_color() -> String {
    let c: [u8; 3] = rand::thread_rng().gen();
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn percent_encode(text: &str) -> String {
    // encodeURIComponent: everything but A-Z a-z 0-9 - _ . ! ~ * ' ( )
    let mut out = String::with_capacity(text.len() * 2);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn mime() -> (&'static str, &'static str) {
    pick(MIME)
}

fn file_name() -> String {
    format!("{}.{}", lorem_words(2).replace(' ', "_"), mime().1)
}

fn date_within(future: bool, span: Duration) -> String {
    let offset = Duration::from_millis(rand::thread_rng().gen_range(1..=span.as_millis() as u64));
    let now = SystemTime::now();
    let at = if future {
        now + offset
    } else {
        now.checked_sub(offset).unwrap_or(UNIX_EPOCH)
    };
    iso_time(at)
}

const YEAR: Duration = Duration::from_secs(365 * 86_400);

/// A fresh value of the dynamic variable `name` (without its `$`), or None
/// for a name Bruno does not know.
pub fn generate(name: &str) -> Option<String> {
    let mut rng = rand::thread_rng();
    Some(match name {
        "guid" | "randomUUID" => uuid(),
        "timestamp" => SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .to_string(),
        "isoTimestamp" => iso_time(SystemTime::now()),
        "randomNanoId" => chars_from(
            b"useandom-26T198340PX75pxJACKVERYMINDBUSHWOLF_GQZbfghjklqvwyzrict",
            21,
        ),
        "randomAlphaNumeric" => chars_from(ALNUM, 1),
        "randomBoolean" => rng.gen_bool(0.5).to_string(),
        "randomInt" => rng.gen_range(0..=1000).to_string(),
        "randomColor" => pick(COLOR).into(),
        "randomHexColor" => hex_color(),
        "randomAbbreviation" => pick(ABBREVIATION).into(),
        "randomIP" => {
            if rng.gen_bool(0.5) {
                ipv4()
            } else {
                ipv6()
            }
        }
        "randomIPV4" => ipv4(),
        "randomIPV6" => ipv6(),
        "randomMACAddress" => {
            let b: [u8; 6] = rng.gen();
            b.iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(":")
        }
        "randomPassword" => chars_from(
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_",
            15,
        ),
        "randomLocale" | "randomCountryCode" => pick(COUNTRY).1.into(),
        "randomUserAgent" => pick(USER_AGENT).into(),
        "randomProtocol" => pick(&["http", "https"]).into(),
        "randomSemver" => format!(
            "{}.{}.{}",
            rng.gen_range(0..10),
            rng.gen_range(0..10),
            rng.gen_range(0..10)
        ),
        "randomFirstName" => first_name().into(),
        "randomLastName" => last_name().into(),
        "randomFullName" => format!("{} {}", first_name(), last_name()),
        "randomNamePrefix" => pick(PREFIX).into(),
        "randomNameSuffix" => pick(SUFFIX).into(),
        "randomJobArea" => pick(JOB_AREA).into(),
        "randomJobDescriptor" => pick(JOB_DESCRIPTOR).into(),
        "randomJobTitle" => format!(
            "{} {} {}",
            pick(JOB_DESCRIPTOR),
            pick(JOB_AREA),
            pick(JOB_TYPE)
        ),
        "randomJobType" => pick(JOB_TYPE).into(),
        "randomPhoneNumber" => format!("({}) {}-{}", digits(3), digits(3), digits(4)),
        "randomPhoneNumberExt" => {
            format!("({}) {}-{} x{}", digits(3), digits(3), digits(4), digits(3))
        }
        "randomCity" => pick(CITY).into(),
        "randomStreetName" => street_name(),
        "randomStreetAddress" => {
            let len = rng.gen_range(3..=5);
            let number = (rng.gen_range(1..=9).to_string() + &digits(len - 1)).to_string();
            format!("{number} {}", street_name())
        }
        "randomCountry" => pick(COUNTRY).0.into(),
        "randomLatitude" => decimal(rng.gen_range(-90.0..=90.0), 4),
        "randomLongitude" => decimal(rng.gen_range(-180.0..=180.0), 4),
        "randomAvatarImage" => format!(
            "https://avatars.githubusercontent.com/u/{}",
            rng.gen_range(1..100_000_000)
        ),
        "randomImageUrl" => {
            let (w, h) = image_size();
            format!(
                "https://picsum.photos/seed/{}/{w}/{h}",
                chars_from(ALNUM, 10)
            )
        }
        "randomAbstractImage" => flickr("abstract"),
        "randomAnimalsImage" => flickr("animals"),
        "randomBusinessImage" => flickr("business"),
        "randomCatsImage" => flickr("cats"),
        "randomCityImage" => flickr("city"),
        "randomFoodImage" => flickr("food"),
        "randomNightlifeImage" => flickr("nightlife"),
        "randomFashionImage" => flickr("fashion"),
        "randomPeopleImage" => flickr("people"),
        "randomNatureImage" => flickr("nature"),
        "randomSportsImage" => flickr("sports"),
        "randomTransportImage" => flickr("transport"),
        "randomImageDataUri" => {
            let (w, h) = image_size();
            let svg = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" version=\"1.1\" baseProfile=\"full\" width=\"{w}\" height=\"{h}\"><rect width=\"100%\" height=\"100%\" fill=\"{}\"/><text x=\"{}\" y=\"{}\" font-size=\"20\" alignment-baseline=\"middle\" text-anchor=\"middle\" fill=\"white\">{w}x{h}</text></svg>",
                hex_color(),
                w / 2,
                h / 2
            );
            format!("data:image/svg+xml;charset=UTF-8,{}", percent_encode(&svg))
        }
        "randomBankAccount" => digits(8),
        "randomBankAccountName" => format!("{} Account", pick(ACCOUNT_TYPE)),
        "randomCreditCardMask" => {
            // Bruno: iban().replace(/(?<=.{4})\w(?=.{2})/g, '*')
            let iban = iban();
            let len = iban.chars().count();
            iban.chars()
                .enumerate()
                .map(|(i, c)| {
                    if i >= 4 && i + 2 < len && (c.is_alphanumeric() || c == '_') {
                        '*'
                    } else {
                        c
                    }
                })
                .collect()
        }
        "randomBankAccountBic" => {
            let bank = chars_from(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ", 4);
            let location = chars_from(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789", 2);
            let branch = if rng.gen_bool(0.5) {
                chars_from(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789", 3)
            } else {
                String::new()
            };
            format!("{bank}{}{location}{branch}", pick(COUNTRY).1)
        }
        "randomBankAccountIban" => iban(),
        "randomTransactionType" => pick(TRANSACTION).into(),
        "randomCurrencyCode" => pick(CURRENCY).0.into(),
        "randomCurrencyName" => pick(CURRENCY).1.into(),
        "randomCurrencySymbol" => pick(CURRENCY).2.into(),
        "randomBitcoin" => {
            let len = rng.gen_range(25..=33);
            format!(
                "{}{}",
                pick(&["1", "3"]),
                chars_from(
                    b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz",
                    len
                )
            )
        }
        // Bruno's randomCompanySuffix is also faker.company.name().
        "randomCompanyName" | "randomCompanySuffix" => match rng.gen_range(0..3) {
            0 => format!("{} {}", last_name(), pick(COMPANY_SUFFIX)),
            1 => format!("{} - {}", last_name(), last_name()),
            _ => format!("{}, {} and {}", last_name(), last_name(), last_name()),
        },
        "randomBs" => format!(
            "{} {} {}",
            pick(BUZZ_VERB),
            pick(BUZZ_ADJECTIVE),
            pick(BUZZ_NOUN)
        ),
        "randomBsAdjective" => pick(BUZZ_ADJECTIVE).into(),
        "randomBsBuzz" => pick(BUZZ_VERB).into(),
        "randomBsNoun" => pick(BUZZ_NOUN).into(),
        "randomCatchPhrase" => format!(
            "{} {} {}",
            pick(CATCH_ADJECTIVE),
            pick(CATCH_DESCRIPTOR),
            pick(CATCH_NOUN)
        ),
        "randomCatchPhraseAdjective" => pick(CATCH_ADJECTIVE).into(),
        "randomCatchPhraseDescriptor" => pick(CATCH_DESCRIPTOR).into(),
        "randomCatchPhraseNoun" => pick(CATCH_NOUN).into(),
        "randomDatabaseColumn" => pick(DB_COLUMN).into(),
        "randomDatabaseType" => pick(DB_TYPE).into(),
        "randomDatabaseCollation" => pick(DB_COLLATION).into(),
        "randomDatabaseEngine" => pick(DB_ENGINE).into(),
        "randomDateFuture" => date_within(true, YEAR),
        "randomDatePast" => date_within(false, YEAR),
        "randomDateRecent" => date_within(false, Duration::from_secs(86_400)),
        "randomWeekday" => pick(WEEKDAY).into(),
        "randomMonth" => pick(MONTH).into(),
        "randomDomainName" => domain_name(),
        "randomDomainSuffix" => pick(DOMAIN_SUFFIX).into(),
        "randomDomainWord" => domain_word(),
        "randomEmail" => email(FREE_EMAIL),
        "randomExampleEmail" => email(EXAMPLE_EMAIL),
        "randomUserName" => user_name(),
        "randomUrl" => format!(
            "https://{}{}",
            domain_name(),
            if rng.gen_bool(0.5) { "/" } else { "" }
        ),
        "randomFileName" => file_name(),
        "randomFileType" => mime().0.split('/').next().unwrap_or_default().into(),
        "randomFileExt" => mime().1.into(),
        "randomCommonFileName" => {
            format!("{}.{}", lorem_words(2).replace(' ', "_"), pick(COMMON_EXT))
        }
        "randomCommonFileType" => pick(COMMON_TYPE).into(),
        "randomCommonFileExt" => pick(COMMON_EXT).into(),
        "randomFilePath" => format!("{}/{}", pick(DIRECTORY), file_name()),
        "randomDirectoryPath" => pick(DIRECTORY).into(),
        "randomMimeType" => mime().0.into(),
        "randomPrice" => format!("{:.2}", rng.gen_range(100..=100_000) as f64 / 100.),
        "randomProduct" => pick(PRODUCT).into(),
        "randomProductAdjective" => pick(PRODUCT_ADJECTIVE).into(),
        "randomProductMaterial" => pick(PRODUCT_MATERIAL).into(),
        "randomProductName" => format!(
            "{} {} {}",
            pick(PRODUCT_ADJECTIVE),
            pick(PRODUCT_MATERIAL),
            pick(PRODUCT)
        ),
        "randomDepartment" => pick(DEPARTMENT).into(),
        "randomNoun" | "randomWord" => pick(HACKER_NOUN).into(),
        "randomVerb" => pick(HACKER_VERB).into(),
        "randomIngverb" => pick(HACKER_INGVERB).into(),
        "randomAdjective" => pick(HACKER_ADJECTIVE).into(),
        "randomWords" | "randomLoremWords" => lorem_words(3),
        "randomPhrase" => match rng.gen_range(0..3) {
            0 => format!(
                "If we {} the {}, we can get to the {} {} through the {} {} {}!",
                pick(HACKER_VERB),
                pick(HACKER_NOUN),
                pick(ABBREVIATION),
                pick(HACKER_NOUN),
                pick(HACKER_ADJECTIVE),
                pick(ABBREVIATION),
                pick(HACKER_NOUN)
            ),
            1 => format!(
                "Try to {} the {} {}, maybe it will {} the {} {}!",
                pick(HACKER_VERB),
                pick(ABBREVIATION),
                pick(HACKER_NOUN),
                pick(HACKER_VERB),
                pick(HACKER_ADJECTIVE),
                pick(HACKER_NOUN)
            ),
            _ => format!(
                "I'll {} the {} {} {}, that should {} the {} {}!",
                pick(HACKER_VERB),
                pick(HACKER_ADJECTIVE),
                pick(ABBREVIATION),
                pick(HACKER_NOUN),
                pick(HACKER_VERB),
                pick(ABBREVIATION),
                pick(HACKER_NOUN)
            ),
        },
        "randomLoremWord" => pick(LOREM).into(),
        "randomLoremSentence" => sentence(),
        "randomLoremSentences" => sentences(rng.gen_range(2..=6), " "),
        "randomLoremParagraph" => paragraph(),
        "randomLoremParagraphs" => (0..3).map(|_| paragraph()).collect::<Vec<_>>().join("\n"),
        "randomLoremText" => match rng.gen_range(0..3) {
            0 => sentence(),
            1 => paragraph(),
            _ => sentences(rng.gen_range(2..=6), " "),
        },
        "randomLoremSlug" => lorem_words(3).replace(' ', "-"),
        "randomLoremLines" => sentences(rng.gen_range(1..=5), "\n"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_name_generates_and_no_other_does() {
        for name in NAMES {
            let value = generate(name).unwrap_or_else(|| panic!("{name} has no generator"));
            assert!(!value.is_empty(), "{name} is empty");
        }
        assert_eq!(NAMES.len(), 120);
        assert!(generate("notAThing").is_none());
        assert!(generate("").is_none());
    }

    #[test]
    fn values_have_bruno_formats() {
        let uuid = generate("guid").unwrap();
        assert_eq!(uuid.len(), 36);
        assert_eq!(&uuid[14..15], "4");
        assert!(uuid.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
        let int: u32 = generate("randomInt").unwrap().parse().unwrap();
        assert!(int <= 1000);
        assert!(matches!(
            generate("randomBoolean").unwrap().as_str(),
            "true" | "false"
        ));
        let ts: u64 = generate("timestamp").unwrap().parse().unwrap();
        assert!(ts > 1_700_000_000);
        let iso = generate("isoTimestamp").unwrap();
        assert_eq!(iso.len(), 24);
        assert!(iso.ends_with('Z') && &iso[10..11] == "T");
        assert_eq!(generate("randomNanoId").unwrap().len(), 21);
        assert_eq!(generate("randomPassword").unwrap().len(), 15);
        let ip: Vec<u8> = generate("randomIPV4")
            .unwrap()
            .split('.')
            .map(|p| p.parse().unwrap())
            .collect();
        assert_eq!(ip.len(), 4);
        assert_eq!(generate("randomIPV6").unwrap().split(':').count(), 8);
        assert_eq!(generate("randomMACAddress").unwrap().len(), 17);
        assert!(generate("randomEmail").unwrap().contains('@'));
        assert!(generate("randomHexColor").unwrap().starts_with('#'));
        let price = generate("randomPrice").unwrap();
        assert_eq!(price.split('.').nth(1).unwrap().len(), 2);
        assert!(generate("randomAbstractImage")
            .unwrap()
            .starts_with("https://loremflickr.com/"));
        let lat: f64 = generate("randomLatitude").unwrap().parse().unwrap();
        assert!((-90.0..=90.0).contains(&lat));
    }

    #[test]
    fn iban_check_digits_validate() {
        for _ in 0..20 {
            let iban = iban();
            let moved = format!("{}{}", &iban[4..], &iban[..4]);
            let mut remainder = 0u32;
            for c in moved.chars() {
                let n = c.to_digit(36).unwrap();
                for d in n.to_string().bytes() {
                    remainder = (remainder * 10 + u32::from(d - b'0')) % 97;
                }
            }
            assert_eq!(remainder, 1, "{iban}");
        }
        let mask = generate("randomCreditCardMask").unwrap();
        assert!(mask[4..mask.len() - 2].chars().all(|c| c == '*'));
    }

    #[test]
    fn iso_time_matches_javascript() {
        let at = UNIX_EPOCH + Duration::from_millis(1_766_050_215_042);
        assert_eq!(iso_time(at), "2025-12-18T09:30:15.042Z");
        assert_eq!(iso_time(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
        let leap = UNIX_EPOCH + Duration::from_secs(951_782_400);
        assert_eq!(iso_time(leap), "2000-02-29T00:00:00.000Z");
    }

    #[test]
    fn placeholder_names_follow_bruno_pattern() {
        assert_eq!(placeholder_name("$guid"), Some("guid"));
        assert_eq!(placeholder_name("$a_1"), Some("a_1"));
        assert_eq!(placeholder_name(" $guid"), None);
        assert_eq!(placeholder_name("$guid "), None);
        assert_eq!(placeholder_name("$"), None);
        assert_eq!(placeholder_name("$a.b"), None);
        assert_eq!(placeholder_name("guid"), None);
    }
}
