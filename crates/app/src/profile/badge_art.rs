//! `Shared/BadgeArt.swift`: each badge's sticker.

use trop::profile::badge_tally::BadgeKind;

use crate::stickers::{Art, bar, dot, fill, line};

pub fn art(kind: BadgeKind) -> Art {
    match kind {
        BadgeKind::NightOwl => NIGHT_OWL,
        BadgeKind::EarlyBird => EARLY_BIRD,
        BadgeKind::LoyalPup => LOYAL_PUP,
        BadgeKind::Streak => STREAK,
        BadgeKind::Explorer => EXPLORER,
        BadgeKind::PodcastSage => PODCAST_SAGE,
        BadgeKind::TimeBender => TIME_BENDER,
        BadgeKind::FirstSteps => FIRST_STEPS,
        BadgeKind::ThousandClub => THOUSAND_CLUB,
        BadgeKind::HundredHours => HUNDRED_HOURS,
        BadgeKind::Marathon => MARATHON,
        BadgeKind::WeekendWarrior => WEEKEND_WARRIOR,
        BadgeKind::LunchBreak => LUNCH_BREAK,
        BadgeKind::Insomniac => INSOMNIAC,
        BadgeKind::IronPaw => IRON_PAW,
        BadgeKind::OldFriend => OLD_FRIEND,
        BadgeKind::OnRepeat => ON_REPEAT,
        BadgeKind::Superfan => SUPERFAN,
        BadgeKind::DeepDiver => DEEP_DIVER,
        BadgeKind::Collector => COLLECTOR,
        BadgeKind::VarietyPack => VARIETY_PACK,
        BadgeKind::PodcastPup => PODCAST_PUP,
        BadgeKind::BingeListener => BINGE_LISTENER,
        BadgeKind::PrimeTime => PRIME_TIME,
        BadgeKind::AroundTheClock => AROUND_THE_CLOCK,
        BadgeKind::MondayMood => MONDAY_MOOD,
        BadgeKind::BlackCat => BLACK_CAT,
        BadgeKind::SpookyPup => SPOOKY_PUP,
        BadgeKind::NewYearPup => NEW_YEAR_PUP,
        BadgeKind::MusicDay => MUSIC_DAY,
        BadgeKind::AllSeasons => ALL_SEASONS,
        BadgeKind::DiamondPaw => DIAMOND_PAW,
        BadgeKind::DogYear => DOG_YEAR,
        BadgeKind::Boomerang => BOOMERANG,
        BadgeKind::GoodHabit => GOOD_HABIT,
        BadgeKind::HighFive => HIGH_FIVE,
        BadgeKind::TopDog => TOP_DOG,
        BadgeKind::Summit => SUMMIT,
        BadgeKind::LongStory => LONG_STORY,
        BadgeKind::FullBowl => FULL_BOWL,
        BadgeKind::ShortAndSweet => SHORT_AND_SWEET,
        BadgeKind::Globetrotter => GLOBETROTTER,
        BadgeKind::BestBuddy => BEST_BUDDY,
        BadgeKind::PackLeader => PACK_LEADER,
        BadgeKind::ComfortSong => COMFORT_SONG,
        BadgeKind::Throwback => THROWBACK,
        BadgeKind::ShowHopper => SHOW_HOPPER,
        BadgeKind::Takeover => TAKEOVER,
        BadgeKind::LongJam => LONG_JAM,
        BadgeKind::HomeTapes => HOME_TAPES,
    }
}

const NIGHT_OWL: Art = &[
    fill(
        "M22 12Q32 22 50 21Q68 22 78 12Q84 30 82 52Q84 91 50 92Q16 91 18 52Q16 30 22 12Z",
        0x6b4fd8,
    ),
    fill(
        "M50 54C64 54 69 66 66 78C62 87 38 87 34 78C31 66 36 54 50 54Z",
        0xcdbcff,
    ),
    line("M22 56Q20 72 30 83M78 56Q80 72 70 83", 0x4a30ad, 8.0),
    dot(35.0, 40.0, 14.0, 0xfff4d6),
    dot(65.0, 40.0, 14.0, 0xfff4d6),
    dot(38.0, 41.0, 7.0, 0x1e1740),
    dot(62.0, 41.0, 7.0, 0x1e1740),
    dot(40.5, 38.5, 2.2, 0xffffff),
    dot(64.5, 38.5, 2.2, 0xffffff),
    fill("M44 48L56 48L50 59Z", 0xffa51f),
    line("M43 68L47 71M53 71L57 68M47 77L50 79L53 77", 0x8e78e6, 3.5),
];

const EARLY_BIRD: Art = &[
    dot(66.0, 33.0, 25.0, 0xffd23e),
    line("M22 62L9 46", 0x1667bd, 13.0),
    dot(46.0, 58.0, 29.0, 0x2f9bff),
    fill(
        "M46 87C62 87 74 76 74 62C62 60 48 68 34 84Q40 87 46 87Z",
        0xe6f5ff,
    ),
    fill("M72 50L89 56L72 63Z", 0xff8a1f),
    dot(58.0, 49.0, 4.4, 0x10233d),
    dot(59.4, 47.6, 1.4, 0xffffff),
    line("M28 54Q34 72 50 66", 0x1667bd, 10.0),
    line("M40 88L40 92M54 87L54 92", 0xff8a1f, 5.0),
];

const LOYAL_PUP: Art = &[
    line(
        "M14 36C14 16 86 16 86 36C86 56 14 56 14 36Z",
        0xe0453a,
        14.0,
    ),
    line("M22 27Q32 21 45 20", 0xff9b92, 4.5),
    line("M50 50L50 56", 0xb78a12, 8.0),
    dot(50.0, 72.0, 20.0, 0xf5c542),
    fill(
        "M50 84C39 76 36 70 39 65C42 61 48 62 50 67C52 62 58 61 61 65C64 70 61 76 50 84Z",
        0xe0453a,
    ),
];

const STREAK: Art = &[
    fill("M28 54L8 40Q6 56 13 66Q18 74 30 76Z", 0xb5281c),
    fill("M72 54L92 40Q94 56 87 66Q82 74 70 76Z", 0xb5281c),
    fill(
        "M52 8C55 24 80 38 80 63C80 82 66 92 50 92C34 92 20 82 20 63C20 50 29 44 33 31Q37 38 42 38C41 27 45 17 52 8Z",
        0xff5a36,
    ),
    fill(
        "M50 64C60 64 67 70 67 78C67 86 59 89 50 89C41 89 33 86 33 78C33 70 40 64 50 64Z",
        0xffc93c,
    ),
    dot(40.0, 56.0, 5.5, 0x3b0f0a),
    dot(60.0, 56.0, 5.5, 0x3b0f0a),
    dot(41.8, 54.2, 1.8, 0xffffff),
    dot(61.8, 54.2, 1.8, 0xffffff),
    dot(45.0, 73.0, 2.0, 0xb5281c),
    dot(55.0, 73.0, 2.0, 0xb5281c),
    line("M43 80Q50 85 57 80", 0xb5281c, 3.5),
];

const EXPLORER: Art = &[
    line("M50 8L50 12", 0x0b6f64, 14.0),
    dot(50.0, 54.0, 39.0, 0x14a594),
    dot(50.0, 54.0, 28.0, 0xf0fffb),
    dot(50.0, 31.0, 2.6, 0x0b6f64),
    dot(50.0, 77.0, 2.6, 0x0b6f64),
    dot(27.0, 54.0, 2.6, 0x0b6f64),
    dot(73.0, 54.0, 2.6, 0x0b6f64),
    fill("M65 37L55.5 59L44.5 49Z", 0xe0453a),
    fill("M35 71L55.5 59L44.5 49Z", 0x23305f),
    dot(50.0, 54.0, 4.0, 0xffd23e),
    line("M19 46Q23 31 36 24", 0x86ead9, 5.0),
];

const PODCAST_SAGE: Art = &[
    line("M30 34L68 12", 0x8a93a5, 6.0),
    bar(8.0, 32.0, 84.0, 56.0, 14.0, 0xe0653a),
    dot(34.0, 60.0, 18.0, 0xfff1dc),
    dot(34.0, 60.0, 8.0, 0xb8463a),
    bar(60.0, 44.0, 24.0, 10.0, 4.0, 0xffe79e),
    dot(64.0, 72.0, 5.0, 0xfff1dc),
    dot(80.0, 72.0, 5.0, 0xfff1dc),
];

const TIME_BENDER: Art = &[
    fill("M16 26L46 50L16 74Z", 0x62a6ff),
    line("M16 26L46 50L16 74Z", 0x62a6ff, 13.0),
    fill("M52 26L84 50L52 74Z", 0x1f5fe0),
    line("M52 26L84 50L52 74Z", 0x1f5fe0, 13.0),
    line("M15 30L15 42", 0xd7e9ff, 5.0),
    line("M51 30L51 42", 0x9dc6ff, 5.0),
];

const FIRST_STEPS: Art = &[
    line("M50 16Q46 8 40 9M50 16Q52 7 59 8", 0xff9f1f, 5.0),
    dot(50.0, 39.0, 26.0, 0xffdb3d),
    dot(40.0, 36.0, 3.8, 0x3a2a08),
    dot(60.0, 36.0, 3.8, 0x3a2a08),
    fill("M44 41L56 41L50 49Z", 0xff8a1f),
    fill(
        "M14 56L26 47L35 57L43 48L50 58L57 48L65 57L74 47L86 56C86 80 70 92 50 92C30 92 14 80 14 56Z",
        0x8fd0f5,
    ),
    dot(32.0, 72.0, 4.5, 0x4ba3d8),
    dot(54.0, 78.0, 5.5, 0x4ba3d8),
    dot(70.0, 68.0, 4.0, 0x4ba3d8),
];

const THOUSAND_CLUB: Art = &[
    fill(
        "M13 24L87 24Q92 24 92 29L92 40Q82 42 82 50Q82 58 92 60L92 71Q92 76 87 76L13 76Q8 76 8 71L8 60Q18 58 18 50Q18 42 8 40L8 29Q8 24 13 24Z",
        0xf2468e,
    ),
    fill(
        "M44 32L49.3 43.7L62.1 45.1L52.6 53.8L55.2 66.4L44 60L32.8 66.4L35.4 53.8L25.9 45.1L38.7 43.7Z",
        0xffe23a,
    ),
    line(
        "M44 32L49.3 43.7L62.1 45.1L52.6 53.8L55.2 66.4L44 60L32.8 66.4L35.4 53.8L25.9 45.1L38.7 43.7Z",
        0xffe23a,
        3.0,
    ),
    line("M71 33L71 37M71 48L71 52M71 63L71 67", 0xffc4dc, 4.5),
];

const HUNDRED_HOURS: Art = &[
    fill(
        "M27 20L73 20C73 38 57 43 57 50C57 57 73 62 73 80L27 80C27 62 43 57 43 50C43 43 27 38 27 20Z",
        0xaee4ff,
    ),
    fill(
        "M33 31L67 31C64 40 53 43 50 49C47 43 36 40 33 31Z",
        0xffa51f,
    ),
    fill(
        "M50 59C59 65 67 70 68 80L32 80C33 70 41 65 50 59Z",
        0xffa51f,
    ),
    line("M50 46L50 64", 0xffa51f, 3.5),
    bar(17.0, 8.0, 66.0, 14.0, 7.0, 0x9a5a2b),
    bar(17.0, 78.0, 66.0, 14.0, 7.0, 0x9a5a2b),
    line("M26 13L42 13", 0xd69b62, 3.5),
];

const MARATHON: Art = &[
    fill(
        "M10 30Q20 42 31 36Q37 32 39 26L61 48Q69 55 82 58Q91 61 91 74L10 74Z",
        0x83cf1b,
    ),
    fill("M10 30Q17 38 25 38L25 74L10 74Z", 0x57980c),
    line("M49 44L42 51M58 51L51 58", 0xf4ffe0, 5.5),
    line("M38 66L66 66", 0x4c870a, 4.5),
    line("M14 80L87 80", 0x23305f, 12.0),
    line("M22 80L30 80M42 80L50 80M62 80L70 80", 0x8fa1d0, 4.0),
];

const WEEKEND_WARRIOR: Art = &[
    fill("M50 14L84 78Q50 96 16 78Z", 0xb63fd0),
    line("M42 33Q50 37 58 33", 0xffe23a, 7.0),
    line("M32 53Q50 63 68 53", 0x62e0b4, 8.0),
    line("M18 79Q50 94 82 79", 0x7a2394, 9.0),
    dot(50.0, 14.0, 10.0, 0xffe23a),
    dot(47.0, 11.0, 3.0, 0xfff8c2),
    dot(38.0, 70.0, 4.0, 0xffc4f2),
    dot(62.0, 71.0, 4.0, 0xffc4f2),
];

const LUNCH_BREAK: Art = &[
    bar(10.0, 68.0, 80.0, 20.0, 9.0, 0xc97a2c),
    line("M18 66L82 66", 0xa8452e, 11.0),
    fill("M16 55L84 55L62 72L54 62L24 62Z", 0xffd23e),
    line(
        "M14 53Q22 61 32 53Q41 47 50 54Q59 61 68 53Q77 47 86 54",
        0x5fbf2f,
        9.0,
    ),
    fill("M10 47C10 22 28 13 50 13C72 13 90 22 90 47Z", 0xeda64a),
    line(
        "M32 30L35 28M49 25L52 26M64 32L67 34M44 38L47 37",
        0xfff0cf,
        4.0,
    ),
];

const INSOMNIAC: Art = &[
    fill(
        "M60 9C33 5 11 25 11 51C11 78 36 96 61 89C71 86 79 80 84 72C62 77 43 65 42 45C41 30 48 17 60 9Z",
        0xffd84a,
    ),
    dot(29.0, 48.0, 4.2, 0x4b3a05),
    dot(30.4, 46.6, 1.4, 0xffffff),
    line("M33 64Q40 68 45 64", 0x4b3a05, 3.5),
    dot(25.0, 60.0, 3.6, 0xffab4a),
    fill(
        "M74 19L78.1 28.3L88.3 29.4L80.7 36.2L82.8 46.1L74 41L65.2 46.1L67.3 36.2L59.7 29.4L69.9 28.3Z",
        0x8a7bff,
    ),
    line(
        "M74 19L78.1 28.3L88.3 29.4L80.7 36.2L82.8 46.1L74 41L65.2 46.1L67.3 36.2L59.7 29.4L69.9 28.3Z",
        0x8a7bff,
        3.0,
    ),
];

const IRON_PAW: Art = &[
    dot(20.0, 47.0, 11.0, 0x66758e),
    dot(38.0, 24.0, 12.0, 0x66758e),
    dot(62.0, 24.0, 12.0, 0x66758e),
    dot(80.0, 47.0, 11.0, 0x66758e),
    fill(
        "M50 45C65 45 78 62 76 75C74 88 61 88 50 84C39 88 26 88 24 75C22 62 35 45 50 45Z",
        0x66758e,
    ),
    line("M35 65Q40 55 50 54", 0xcfdaea, 5.5),
    line(
        "M16 45L18 42M34 22L36 18M58 22L60 18M76 45L78 42",
        0xcfdaea,
        4.0,
    ),
];

const OLD_FRIEND: Art = &[
    dot(20.0, 64.0, 13.0, 0xe6b667),
    dot(36.0, 80.0, 13.0, 0xe6b667),
    dot(64.0, 20.0, 13.0, 0xe6b667),
    dot(80.0, 36.0, 13.0, 0xe6b667),
    line("M31 69L69 31", 0xe6b667, 24.0),
    line("M41 52L57 36", 0xfff0cc, 6.0),
    line("M15 63L17 59M62 15L58 18", 0xfff0cc, 4.5),
];

const ON_REPEAT: Art = &[
    line("M18 60Q14 25 50 25L58 25", 0x14b3d6, 14.0),
    fill("M58 11L80 25L58 39Z", 0x14b3d6),
    line("M58 11L80 25L58 39Z", 0x14b3d6, 6.0),
    line("M82 40Q86 75 50 75L42 75", 0x0a7299, 14.0),
    fill("M42 61L20 75L42 89Z", 0x0a7299),
    line("M42 61L20 75L42 89Z", 0x0a7299, 6.0),
    line("M19 48Q21 33 36 26", 0xb6f1ff, 4.5),
];

const SUPERFAN: Art = &[
    fill(
        "M50 15L61.2 37.6L86.1 41.3L68.1 58.9L72.3 83.7L50 72L27.7 83.7L31.9 58.9L13.9 41.3L38.8 37.6Z",
        0xffb81f,
    ),
    line(
        "M50 15L61.2 37.6L86.1 41.3L68.1 58.9L72.3 83.7L50 72L27.7 83.7L31.9 58.9L13.9 41.3L38.8 37.6Z",
        0xffb81f,
        11.0,
    ),
    line("M36 39L24 41", 0xfff0a6, 6.0),
    dot(41.0, 51.0, 4.0, 0x4b3205),
    dot(59.0, 51.0, 4.0, 0x4b3205),
    fill("M42 59Q50 73 58 59Z", 0x8a2a1c),
];

const DEEP_DIVER: Art = &[
    line("M86 20L86 66Q86 86 66 86L58 86", 0xff8a1f, 10.0),
    line("M86 13L86 22", 0xe0453a, 11.0),
    bar(8.0, 32.0, 68.0, 44.0, 20.0, 0x1f5fe0),
    fill("M30 70L54 70L50 84Q42 90 34 84Z", 0x1f5fe0),
    bar(16.0, 40.0, 52.0, 28.0, 13.0, 0xa5ebff),
    fill("M34 70Q42 56 50 70Z", 0x1f5fe0),
    line("M25 53L33 46", 0xffffff, 5.0),
];

const COLLECTOR: Art = &[
    bar(12.0, 66.0, 76.0, 23.0, 6.0, 0x23305f),
    bar(26.0, 72.0, 34.0, 11.0, 3.0, 0xcfe0ff),
    dot(76.0, 77.5, 4.0, 0x8fa1d0),
    bar(18.0, 41.0, 74.0, 23.0, 6.0, 0xe0453a),
    bar(44.0, 47.0, 36.0, 11.0, 3.0, 0xffe1d6),
    dot(30.0, 52.5, 4.0, 0xffaaa2),
    bar(8.0, 16.0, 74.0, 23.0, 6.0, 0x14a594),
    bar(20.0, 22.0, 34.0, 11.0, 3.0, 0xe3fff9),
    dot(70.0, 27.5, 4.0, 0x86ead9),
];

const VARIETY_PACK: Art = &[
    fill(
        "M52 12C78 12 93 29 93 49C93 64 81 67 71 65C61 63 57 71 61 79C64 87 57 90 48 90C24 90 7 73 7 52C7 29 26 12 52 12Z",
        0xd98e4b,
    ),
    dot(30.0, 34.0, 8.0, 0xe0453a),
    dot(52.0, 26.0, 8.0, 0xffe23a),
    dot(74.0, 36.0, 8.0, 0x2f7bff),
    dot(23.0, 56.0, 8.0, 0x62d946),
    dot(37.0, 74.0, 8.0, 0xb63fd0),
];

const PODCAST_PUP: Art = &[
    line("M24 46Q24 74 50 74Q76 74 76 46", 0x5b6475, 8.0),
    line("M50 74L50 88M36 90L64 90", 0x5b6475, 8.0),
    bar(34.0, 8.0, 32.0, 54.0, 16.0, 0x8f6cf0),
    line("M44 30L56 30M44 40L56 40", 0x4a30ad, 4.0),
    line("M43 22Q44 15 50 14", 0xdfd1ff, 5.0),
];

const BINGE_LISTENER: Art = &[
    line("M16 62Q14 14 50 14Q86 14 84 62", 0x2f7bff, 11.0),
    bar(8.0, 52.0, 22.0, 38.0, 10.0, 0x1f4fd8),
    bar(70.0, 52.0, 22.0, 38.0, 10.0, 0x1f4fd8),
    line("M26 60L26 82M74 60L74 82", 0x8fc0ff, 5.0),
    line("M28 32Q36 21 50 21", 0xb5d8ff, 4.0),
];

const PRIME_TIME: Art = &[
    line("M25 80L25 89M75 80L75 89", 0x6b3a1e, 7.0),
    bar(20.0, 22.0, 60.0, 46.0, 14.0, 0xd9487d),
    line("M50 30L50 48", 0xa82a5b, 4.0),
    bar(18.0, 54.0, 64.0, 28.0, 8.0, 0xf78bb0),
    line("M50 60L50 74", 0xd9487d, 3.5),
    bar(7.0, 42.0, 20.0, 41.0, 10.0, 0xb8326a),
    bar(73.0, 42.0, 20.0, 41.0, 10.0, 0xb8326a),
    line("M13 54Q13 49 18 48", 0xffc0d6, 4.0),
];

const AROUND_THE_CLOCK: Art = &[
    line("M18 50L9 50M28 28L21 21M28 72L21 79", 0xff8a1f, 7.0),
    fill(
        "M50 16C31 16 16 31 16 50C16 69 31 84 50 84L52 84L52 16Z",
        0xffc21f,
    ),
    fill("M50 16C69 16 84 31 84 50C84 69 69 84 50 84Z", 0x2b3a8f),
    dot(64.0, 34.0, 3.2, 0xfff3c4),
    dot(73.0, 48.0, 2.4, 0xfff3c4),
    dot(61.0, 56.0, 2.2, 0xfff3c4),
    dot(67.0, 67.0, 3.2, 0xfff3c4),
    line("M25 47Q27 35 37 28", 0xfff0a6, 5.5),
];

const MONDAY_MOOD: Art = &[
    line("M36 28Q29 21 36 12M54 28Q47 21 54 12", 0xa9b4c7, 5.5),
    line("M70 49Q91 45 89 60Q87 74 68 74", 0xc9502f, 9.0),
    bar(14.0, 37.0, 60.0, 53.0, 15.0, 0xf0714a),
    bar(21.0, 42.0, 46.0, 11.0, 5.5, 0x6b3a1e),
    dot(35.0, 67.0, 3.8, 0x4d1606),
    dot(53.0, 67.0, 3.8, 0x4d1606),
    line("M39 78L49 78", 0x4d1606, 3.8),
];

const BLACK_CAT: Art = &[
    line(
        "M24 66L9 62M24 73L10 77M76 66L91 62M76 73L90 77",
        0x8d93b8,
        3.5,
    ),
    fill("M18 52L17 11Q34 15 46 28Z", 0x34364f),
    fill("M82 52L83 11Q66 15 54 28Z", 0x34364f),
    fill("M24 34L23 20Q31 23 36 29Z", 0xff8fb1),
    fill("M76 34L77 20Q69 23 64 29Z", 0xff8fb1),
    dot(50.0, 57.0, 34.0, 0x34364f),
    dot(36.0, 53.0, 9.0, 0xffe23a),
    dot(64.0, 53.0, 9.0, 0xffe23a),
    line("M36 48L36 58M64 48L64 58", 0x14152b, 4.0),
    fill("M45 65L55 65L50 71Z", 0xff8fb1),
    line("M50 71Q46 79 40 75M50 71Q54 79 60 75", 0xa5abd0, 3.2),
];

const SPOOKY_PUP: Art = &[
    line("M50 28Q49 16 59 11", 0x3f7a0a, 9.0),
    bar(7.0, 31.0, 42.0, 57.0, 21.0, 0xe8731a),
    bar(51.0, 31.0, 42.0, 57.0, 21.0, 0xe8731a),
    bar(27.0, 27.0, 46.0, 64.0, 23.0, 0xff8f2e),
    fill("M29 54L45 54L37 41Z", 0x4a1d00),
    fill("M55 54L71 54L63 41Z", 0x4a1d00),
    fill("M27 63Q50 72 73 63Q68 83 50 83Q32 83 27 63Z", 0x4a1d00),
    fill("M44 67L53 67L53 74L44 74Z", 0xff8f2e),
    line("M15 52Q15 43 21 39", 0xffc48a, 4.5),
];

const NEW_YEAR_PUP: Art = &[
    line("M44 46Q52 32 42 18", 0x2f7bff, 6.0),
    line("M57 59Q72 48 86 58", 0x3fb04a, 6.0),
    line("M53 49L72 27", 0xb63fd0, 6.0),
    dot(27.0, 25.0, 5.0, 0xe0453a),
    dot(60.0, 14.0, 5.0, 0xffb81f),
    dot(87.0, 19.0, 5.5, 0x14a594),
    dot(88.0, 39.0, 4.5, 0xff6f91),
    dot(76.0, 76.0, 5.0, 0x2f9bff),
    fill("M11 90L30 42L59 71Z", 0xffd23e),
    line("M11 90L30 42L59 71Z", 0xffd23e, 5.0),
    line("M24 59L42 77M17 75L26 84", 0xe0453a, 6.0),
    line("M31 42Q49 47 59 70", 0xc47a00, 7.0),
];

const MUSIC_DAY: Art = &[
    line(
        "M34 20L30 9M19 35L8 31M19 63L8 67M34 78L30 89M66 20L70 9M81 35L92 31M81 63L92 67M66 78L70 89",
        0xff8a1f,
        7.0,
    ),
    dot(50.0, 49.0, 31.0, 0xffd23e),
    line("M30 42Q33 31 43 27", 0xfff0a6, 5.0),
    line("M43 63L43 36L64 32L64 58", 0x4b3205, 6.0),
    dot(37.5, 63.0, 6.5, 0x4b3205),
    dot(58.5, 58.0, 6.5, 0x4b3205),
];

const ALL_SEASONS: Art = &[
    dot(50.0, 28.0, 21.0, 0xff8fb1),
    dot(72.0, 50.0, 21.0, 0xffd23e),
    dot(50.0, 72.0, 21.0, 0xf0713a),
    dot(28.0, 50.0, 21.0, 0x6fc3f2),
    line("M40 22Q43 15 50 14", 0xffd6e3, 4.5),
    dot(50.0, 50.0, 15.0, 0xfff6d6),
    dot(45.0, 48.0, 2.5, 0x4b3205),
    dot(55.0, 48.0, 2.5, 0x4b3205),
    line("M45 54Q50 59 55 54", 0x4b3205, 2.8),
];

const DIAMOND_PAW: Art = &[
    fill("M27 16L73 16L91 40L50 88L9 40Z", 0x4fd0f5),
    line("M27 16L73 16L91 40L50 88L9 40Z", 0x4fd0f5, 6.0),
    fill("M91 40L50 88L68 40L73 16Z", 0x22a9d8),
    line("M17 37L28 22", 0xe3fbff, 5.0),
    dot(33.5, 41.0, 5.2, 0x0b4f78),
    dot(44.0, 32.0, 5.8, 0x0b4f78),
    dot(56.0, 32.0, 5.8, 0x0b4f78),
    dot(66.5, 41.0, 5.2, 0x0b4f78),
    fill(
        "M50 43C58 43 65 52 63 59C62 66 55 65 50 63C45 65 38 66 37 59C35 52 42 43 50 43Z",
        0x0b4f78,
    ),
];

const DOG_YEAR: Art = &[
    line("M12 88L88 88", 0x8fa1d0, 8.0),
    fill("M50 6Q59 15 56 21Q50 27 44 21Q41 15 50 6Z", 0xffb81f),
    bar(45.0, 26.0, 10.0, 26.0, 3.0, 0x2f9bff),
    line("M47 36L53 33", 0xd7ecff, 3.5),
    bar(16.0, 50.0, 68.0, 36.0, 8.0, 0xb9702f),
    fill(
        "M16 64L16 56Q16 45 27 45L73 45Q84 45 84 56L84 64Q78 74 71 65Q65 57 59 67Q50 79 41 67Q35 57 29 65Q22 74 16 64Z",
        0xff8fb1,
    ),
    line("M28 53L32 55M44 56L48 53M62 53L66 56", 0xfff3c4, 3.5),
];

const BOOMERANG: Art = &[
    line("M50 80Q75 75 80 50", 0x8fa1d0, 5.5),
    line("M18 80Q20 22 80 19", 0xc9641a, 21.0),
    line("M28 45Q36 33 49 28", 0xffb36b, 5.5),
    line("M11 70L27 71M70 12L71 28", 0xffe23a, 5.0),
];

const GOOD_HABIT: Art = &[
    line("M50 60L50 36", 0x3f7a0a, 6.5),
    fill("M50 41Q21 43 14 15Q46 11 50 41Z", 0x83cf1b),
    fill("M50 46Q56 18 87 21Q85 51 50 46Z", 0x4fa82a),
    line("M27 23Q36 26 41 33", 0xd0f78f, 4.0),
    fill("M25 62L75 62L68 92L32 92Z", 0xc9502f),
    bar(18.0, 54.0, 64.0, 15.0, 6.0, 0xf0824f),
    dot(42.0, 77.0, 3.0, 0x4d1606),
    dot(58.0, 77.0, 3.0, 0x4d1606),
    line("M46 83Q50 87 54 83", 0x4d1606, 3.0),
];

const HIGH_FIVE: Art = &[
    line(
        "M35 58L28 28M46 54L44 15M58 54L61 15M69 58L77 29M35 78L14 60",
        0xffc933,
        12.5,
    ),
    bar(28.0, 48.0, 48.0, 44.0, 19.0, 0xffc933),
    line("M38 68Q48 60 64 63M40 79Q48 74 54 78", 0xc48a00, 4.0),
    line("M42 18L43 28M59 28L60 18", 0xfff0a6, 3.5),
];

const TOP_DOG: Art = &[
    line(
        "M28 24Q8 21 13 38Q17 52 35 51M72 24Q92 21 87 38Q83 52 65 51",
        0xd18b00,
        7.5,
    ),
    line("M50 60L50 78", 0xd18b00, 11.0),
    bar(27.0, 76.0, 46.0, 16.0, 5.0, 0x6b3a1e),
    fill("M23 11L77 11Q80 63 50 66Q20 63 23 11Z", 0xffcf2e),
    line("M25 12L75 12", 0xffe98f, 7.0),
    line("M42 37L58 37", 0x9a6500, 8.0),
    dot(41.0, 33.0, 5.0, 0x9a6500),
    dot(41.0, 41.0, 5.0, 0x9a6500),
    dot(59.0, 33.0, 5.0, 0x9a6500),
    dot(59.0, 41.0, 5.0, 0x9a6500),
];

const SUMMIT: Art = &[
    line("M48 30L48 9", 0x8a93a5, 5.0),
    fill("M48 7L72 15L48 24Z", 0xe0453a),
    fill("M46 86L72 44L92 86Z", 0x4b5ea8),
    line("M46 86L72 44L92 86Z", 0x4b5ea8, 5.0),
    fill("M9 86L48 30L78 86Z", 0x8496dd),
    line("M9 86L48 30L78 86Z", 0x8496dd, 5.0),
    fill("M48 28L64 57L56 53L49 62L41 53L30 55Z", 0xf2f7ff),
];

const LONG_STORY: Art = &[
    fill(
        "M8 28Q30 18 50 30Q70 18 92 28L92 84Q70 75 50 87Q30 75 8 84Z",
        0x7a4b1d,
    ),
    fill("M13 25Q33 15 50 27L50 80Q33 69 13 77Z", 0xfff3d6),
    fill("M87 25Q67 15 50 27L50 80Q67 69 87 77Z", 0xf5dfb0),
    line(
        "M21 35Q32 32 42 37M21 47Q32 44 42 49M21 59Q32 56 42 61",
        0xc9a66a,
        4.0,
    ),
    line("M58 37Q68 32 79 35M58 49Q68 44 79 47", 0xb78a4a, 4.0),
    fill("M64 54L76 52L76 74L70 68L64 76Z", 0xe0453a),
];

const FULL_BOWL: Art = &[
    dot(27.0, 40.0, 10.0, 0xa35d22),
    dot(73.0, 40.0, 10.0, 0xa35d22),
    dot(38.0, 29.0, 11.0, 0xd98e4b),
    dot(61.0, 28.0, 11.0, 0xc47a38),
    dot(50.0, 39.0, 12.0, 0xb9702f),
    line("M33 26Q36 22 40 23M56 25Q59 21 63 22", 0xf2c08c, 3.5),
    fill("M16 48L84 48L93 82Q94 89 87 89L13 89Q6 89 7 82Z", 0x2f9bff),
    line("M17 49L83 49", 0x1667bd, 8.0),
    line("M41 71L59 71", 0xe6f5ff, 8.0),
    dot(40.0, 67.0, 5.0, 0xe6f5ff),
    dot(40.0, 75.0, 5.0, 0xe6f5ff),
    dot(60.0, 67.0, 5.0, 0xe6f5ff),
    dot(60.0, 75.0, 5.0, 0xe6f5ff),
];

const SHORT_AND_SWEET: Art = &[
    fill("M30 50L10 31Q17 50 10 69Z", 0xffa8c8),
    line("M30 50L10 31Q17 50 10 69Z", 0xffa8c8, 6.0),
    fill("M70 50L90 31Q83 50 90 69Z", 0xffa8c8),
    line("M70 50L90 31Q83 50 90 69Z", 0xffa8c8, 6.0),
    dot(50.0, 50.0, 27.0, 0xe8327f),
    line(
        "M50 51Q56 45 60 51Q62 64 49 64Q34 62 36 47Q40 33 57 35",
        0xffe0ec,
        5.0,
    ),
];

const GLOBETROTTER: Art = &[
    line("M50 80L50 90M33 91L67 91", 0x9a5a2b, 7.0),
    line("M73 12Q98 44 74 70Q56 88 30 78", 0xd69b62, 6.5),
    dot(46.0, 43.0, 33.0, 0x2f9bff),
    fill(
        "M22 28Q33 13 49 18Q55 29 44 34Q42 45 31 44Q19 41 22 28Z",
        0x62c946,
    ),
    fill("M52 43Q65 36 76 44Q75 61 61 69Q49 60 52 43Z", 0x62c946),
    line("M20 53Q23 63 31 68", 0xb5deff, 4.5),
];

const BEST_BUDDY: Art = &[
    fill(
        "M50 90C19 67 7 50 9 33C12 12 38 7 50 27C62 7 88 12 91 33C93 50 81 67 50 90Z",
        0xff4f64,
    ),
    line("M18 33Q21 22 31 20", 0xffc2ca, 5.5),
    dot(37.0, 45.0, 4.4, 0x5d0d18),
    dot(63.0, 45.0, 4.4, 0x5d0d18),
    dot(28.0, 54.0, 4.8, 0xff98a5),
    dot(72.0, 54.0, 4.8, 0xff98a5),
    line("M42 55Q50 64 58 55", 0x5d0d18, 4.0),
];

const PACK_LEADER: Art = &[
    fill("M13 33L32 52L50 20L68 52L87 33L80 78L20 78Z", 0xffc21f),
    line("M13 33L32 52L50 20L68 52L87 33L80 78L20 78Z", 0xffc21f, 7.0),
    dot(13.0, 30.0, 6.5, 0xe0453a),
    dot(50.0, 16.0, 7.5, 0x2f7bff),
    dot(87.0, 30.0, 6.5, 0xe0453a),
    line("M23 54L26 65", 0xfff0a6, 5.0),
    line("M22 80L78 80", 0xc47a00, 13.0),
    dot(33.0, 80.0, 3.5, 0x8ff0cf),
    dot(50.0, 80.0, 4.0, 0xffc0d6),
    dot(67.0, 80.0, 3.5, 0x8ff0cf),
];

const COMFORT_SONG: Art = &[
    dot(23.0, 26.0, 15.0, 0xa8652e),
    dot(77.0, 26.0, 15.0, 0xa8652e),
    dot(23.0, 26.0, 7.5, 0xf0cfa2),
    dot(77.0, 26.0, 7.5, 0xf0cfa2),
    dot(50.0, 55.0, 37.0, 0xc27f42),
    bar(31.0, 55.0, 38.0, 29.0, 14.5, 0xf5dab5),
    dot(34.0, 47.0, 4.5, 0x33190a),
    dot(66.0, 47.0, 4.5, 0x33190a),
    fill("M44 60L56 60L50 67Z", 0x33190a),
    line("M44 60L56 60L50 67Z", 0x33190a, 2.5),
    line("M50 67L50 72M43 73Q50 79 57 73", 0x33190a, 3.0),
];

const THROWBACK: Art = &[
    dot(60.0, 51.0, 33.0, 0x2d2f47),
    line("M85 38Q89 51 85 64M76 34Q82 51 76 68", 0x8f95c2, 3.5),
    dot(60.0, 51.0, 13.0, 0xffe23a),
    bar(6.0, 15.0, 56.0, 72.0, 6.0, 0xf0603a),
    dot(34.0, 45.0, 16.0, 0xffd23e),
    line("M20 45Q27 38 34 45Q41 52 48 45", 0xf0603a, 4.5),
    line("M19 74L49 74", 0xffd0ba, 5.5),
];

const SHOW_HOPPER: Art = &[
    dot(29.0, 29.0, 16.0, 0x45b32f),
    dot(71.0, 29.0, 16.0, 0x45b32f),
    bar(8.0, 31.0, 84.0, 56.0, 28.0, 0x45b32f),
    dot(29.0, 28.0, 10.0, 0xf6fff0),
    dot(71.0, 28.0, 10.0, 0xf6fff0),
    dot(31.0, 29.0, 5.2, 0x14300c),
    dot(69.0, 29.0, 5.2, 0x14300c),
    dot(45.0, 49.0, 2.0, 0x1c5c10),
    dot(55.0, 49.0, 2.0, 0x1c5c10),
    dot(20.0, 57.0, 5.0, 0xffa3b5),
    dot(80.0, 57.0, 5.0, 0xffa3b5),
    line("M29 60Q50 78 71 60", 0x1c5c10, 5.0),
];

const TAKEOVER: Art = &[
    line("M50 76L50 88M30 90L70 90", 0x5b6475, 8.0),
    line("M21 32Q16 43 21 54M79 32Q84 43 79 54", 0xffb02e, 5.0),
    line("M13 22Q6 43 13 64M87 22Q94 43 87 64", 0xff8a1f, 5.5),
    bar(26.0, 8.0, 48.0, 70.0, 14.0, 0x8f3fe0),
    dot(50.0, 27.0, 10.0, 0x3b1470),
    dot(50.0, 27.0, 4.0, 0xd9b8ff),
    dot(50.0, 56.0, 15.0, 0x3b1470),
    dot(50.0, 56.0, 6.0, 0xd9b8ff),
    line("M34 22Q34 16 40 15", 0xd9b8ff, 4.0),
];

const LONG_JAM: Art = &[
    bar(18.0, 26.0, 64.0, 66.0, 16.0, 0xd9284f),
    line("M27 42L27 56", 0xff9db2, 6.0),
    bar(16.0, 10.0, 68.0, 20.0, 7.0, 0xffc933),
    line(
        "M28 16L28 24M42 16L42 24M58 16L58 24M72 16L72 24",
        0xc78600,
        4.0,
    ),
    bar(32.0, 44.0, 44.0, 34.0, 6.0, 0xfff6e0),
    line("M50 68L50 52L63 50L63 65", 0x8a1530, 4.5),
    dot(46.5, 68.0, 4.5, 0x8a1530),
    dot(59.5, 65.0, 4.5, 0x8a1530),
];

const HOME_TAPES: Art = &[
    fill("M50 8L92 40L8 40Z", 0xe0453a),
    line("M50 12L88 40L12 40Z", 0xe0453a, 8.0),
    bar(12.0, 38.0, 76.0, 50.0, 9.0, 0x2f9bff),
    bar(20.0, 46.0, 60.0, 23.0, 5.0, 0xfff6e0),
    dot(35.0, 57.5, 8.0, 0x23305f),
    dot(65.0, 57.5, 8.0, 0x23305f),
    dot(35.0, 57.5, 3.0, 0xfff6e0),
    dot(65.0, 57.5, 3.0, 0xfff6e0),
    line("M44 57.5L56 57.5", 0x8fa1d0, 4.0),
    fill("M30 88L36 75L64 75L70 88Z", 0x1667bd),
    line("M42 25L58 25", 0xff9b92, 5.0),
];
