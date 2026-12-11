-- ScholarFlow account and cloud sync server · schema v1
-- Target: MySQL 8.0.16+ or MariaDB 10.6+, InnoDB, utf8mb4.
-- Protocol: docs/api/account-sync-v1.md · Design: docs/adr/0013-account-sync-interface.md
--
-- Conventions
--   * Times are BIGINT milliseconds since the Unix epoch (UTC), set by the server.
--   * Client-visible identifiers (users, libraries, devices) are lowercase UUID text,
--     the same form the desktop app already uses for library and replica IDs.
--   * Secrets are never stored: passwords as Argon2id PHC strings, tokens as SHA-256.
--   * Sync packets are write-once. UNIQUE (library_id, object_key) is what makes a
--     second upload of the same key fail instead of overwriting.
--   * Raise max_allowed_packet to at least 64M (packets are up to 32 MiB; MariaDB
--     defaults to 16M).
--
-- Not executed against a real server yet: run it on an empty database first.

SET NAMES utf8mb4;

CREATE TABLE schema_migrations (
    version     INT UNSIGNED NOT NULL,
    applied_at  BIGINT NOT NULL,
    PRIMARY KEY (version)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Accounts -----------------------------------------------------------------

CREATE TABLE users (
    id                   BIGINT UNSIGNED NOT NULL AUTO_INCREMENT,
    uuid                 CHAR(36) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    -- Stored lowercased and trimmed by the server; unique per account.
    email                VARCHAR(254) NOT NULL,
    display_name         VARCHAR(80) NOT NULL DEFAULT '',
    -- Argon2id PHC string, e.g. $argon2id$v=19$m=19456,t=2,p=1$<salt>$<hash>
    password_hash        VARCHAR(255) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    status               ENUM('active', 'disabled', 'deleted') NOT NULL DEFAULT 'active',
    email_verified_at    BIGINT NULL,
    storage_quota_bytes  BIGINT UNSIGNED NOT NULL DEFAULT 5368709120,  -- 5 GiB
    storage_used_bytes   BIGINT UNSIGNED NOT NULL DEFAULT 0,
    created_at           BIGINT NOT NULL,
    updated_at           BIGINT NOT NULL,
    PRIMARY KEY (id),
    UNIQUE KEY users_uuid (uuid),
    UNIQUE KEY users_email (email),
    CONSTRAINT users_quota CHECK (storage_used_bytes <= storage_quota_bytes)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- One row per installed app copy. device_uuid is the desktop app's replica ID
-- (the device part of every sync packet key), so the server can check that a
-- device only publishes packets under its own ID.
CREATE TABLE devices (
    id            BIGINT UNSIGNED NOT NULL AUTO_INCREMENT,
    user_id       BIGINT UNSIGNED NOT NULL,
    device_uuid   CHAR(36) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    name          VARCHAR(80) NOT NULL DEFAULT '',
    platform      ENUM('macos', 'windows', 'ios', 'ipados', 'linux', 'other') NOT NULL DEFAULT 'other',
    app_version   VARCHAR(32) NOT NULL DEFAULT '',
    created_at    BIGINT NOT NULL,
    last_seen_at  BIGINT NOT NULL,
    -- Revocation ends every session of the device and blocks further writes.
    revoked_at    BIGINT NULL,
    PRIMARY KEY (id),
    UNIQUE KEY devices_user_device (user_id, device_uuid),
    CONSTRAINT devices_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Login sessions. The access token is short-lived (suggested 15 min); the refresh
-- token is rotated on every use (suggested 60 days). previous_refresh_hash keeps
-- the last rotated-out token: presenting it again means it was copied, and the
-- server should revoke the whole session.
CREATE TABLE sessions (
    id                     BIGINT UNSIGNED NOT NULL AUTO_INCREMENT,
    user_id                BIGINT UNSIGNED NOT NULL,
    device_id              BIGINT UNSIGNED NOT NULL,
    access_token_hash      BINARY(32) NOT NULL,
    access_expires_at      BIGINT NOT NULL,
    refresh_token_hash     BINARY(32) NOT NULL,
    previous_refresh_hash  BINARY(32) NULL,
    refresh_expires_at     BIGINT NOT NULL,
    created_at             BIGINT NOT NULL,
    last_used_at           BIGINT NOT NULL,
    revoked_at             BIGINT NULL,
    PRIMARY KEY (id),
    UNIQUE KEY sessions_access (access_token_hash),
    UNIQUE KEY sessions_refresh (refresh_token_hash),
    KEY sessions_previous_refresh (previous_refresh_hash),
    KEY sessions_device (device_id),
    CONSTRAINT sessions_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT sessions_device FOREIGN KEY (device_id) REFERENCES devices (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- One-time tokens sent by email (verification, password reset). Hashed like sessions.
CREATE TABLE auth_tokens (
    id          BIGINT UNSIGNED NOT NULL AUTO_INCREMENT,
    user_id     BIGINT UNSIGNED NOT NULL,
    purpose     ENUM('verify_email', 'reset_password') NOT NULL,
    token_hash  BINARY(32) NOT NULL,
    created_at  BIGINT NOT NULL,
    expires_at  BIGINT NOT NULL,
    used_at     BIGINT NULL,
    PRIMARY KEY (id),
    UNIQUE KEY auth_tokens_hash (token_hash),
    KEY auth_tokens_user (user_id, purpose),
    CONSTRAINT auth_tokens_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Libraries ----------------------------------------------------------------

-- library_uuid is the desktop library's own UUID (kept across backups and replicas).
CREATE TABLE libraries (
    id            BIGINT UNSIGNED NOT NULL AUTO_INCREMENT,
    library_uuid  CHAR(36) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    owner_id      BIGINT UNSIGNED NOT NULL,
    name          VARCHAR(120) NOT NULL DEFAULT '',
    created_at    BIGINT NOT NULL,
    updated_at    BIGINT NOT NULL,
    deleted_at    BIGINT NULL,
    PRIMARY KEY (id),
    UNIQUE KEY libraries_uuid (library_uuid),
    KEY libraries_owner (owner_id),
    CONSTRAINT libraries_owner FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Who may use a library. v1 only creates the owner row; sharing can add editors
-- and viewers later without changing the sync tables.
CREATE TABLE library_members (
    library_id  BIGINT UNSIGNED NOT NULL,
    user_id     BIGINT UNSIGNED NOT NULL,
    role        ENUM('owner', 'editor', 'viewer') NOT NULL,
    created_at  BIGINT NOT NULL,
    PRIMARY KEY (library_id, user_id),
    KEY library_members_user (user_id),
    CONSTRAINT library_members_library FOREIGN KEY (library_id) REFERENCES libraries (id) ON DELETE CASCADE,
    CONSTRAINT library_members_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Sync packets -------------------------------------------------------------

-- One row per published sync packet. object_key has the form
--   metadata-<library uuid>-<device uuid>-<after:20 digits>-<through:20 digits>.json
-- and is never updated. id is the server sequence clients page through with
-- ?after=<id>, so a reader never misses rows written in the same millisecond.
CREATE TABLE sync_objects (
    id            BIGINT UNSIGNED NOT NULL AUTO_INCREMENT,
    library_id    BIGINT UNSIGNED NOT NULL,
    object_key    VARCHAR(160) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    device_id     BIGINT UNSIGNED NOT NULL,
    body          LONGBLOB NOT NULL,
    byte_size     INT UNSIGNED NOT NULL,
    sha256        BINARY(32) NOT NULL,
    created_at    BIGINT NOT NULL,
    PRIMARY KEY (id),
    UNIQUE KEY sync_objects_key (library_id, object_key),
    KEY sync_objects_library_seq (library_id, id),
    KEY sync_objects_device (device_id),
    -- device_id is an audit reference only (no foreign key), so deleting an account
    -- can cascade through devices and libraries in any order.
    CONSTRAINT sync_objects_library FOREIGN KEY (library_id) REFERENCES libraries (id) ON DELETE CASCADE,
    CONSTRAINT sync_objects_size CHECK (byte_size <= 33554432)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Attachments --------------------------------------------------------------

-- Physical PDF files, one per distinct SHA-256. storage_key is the path on disk
-- or the object-storage key (for example blobs/ab/cd/<sha256 hex>). Rows are
-- removed by a cleanup job once no library_blobs row refers to them.
CREATE TABLE blobs (
    id           BIGINT UNSIGNED NOT NULL AUTO_INCREMENT,
    sha256       BINARY(32) NOT NULL,
    byte_size    BIGINT UNSIGNED NOT NULL,
    storage_key  VARCHAR(255) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    created_at   BIGINT NOT NULL,
    verified_at  BIGINT NOT NULL,
    PRIMARY KEY (id),
    UNIQUE KEY blobs_sha256 (sha256),
    UNIQUE KEY blobs_storage_key (storage_key),
    CONSTRAINT blobs_size CHECK (byte_size <= 104857600)  -- 100 MiB, the app's PDF limit
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Which library holds which PDF. A library gets a row only after one of its
-- devices uploaded the bytes and the server checked the hash, so knowing a hash
-- never grants access to a file another account uploaded.
CREATE TABLE library_blobs (
    library_id   BIGINT UNSIGNED NOT NULL,
    sha256       BINARY(32) NOT NULL,
    blob_id      BIGINT UNSIGNED NOT NULL,
    device_id    BIGINT UNSIGNED NOT NULL,
    created_at   BIGINT NOT NULL,
    PRIMARY KEY (library_id, sha256),
    KEY library_blobs_blob (blob_id),
    CONSTRAINT library_blobs_library FOREIGN KEY (library_id) REFERENCES libraries (id) ON DELETE CASCADE,
    KEY library_blobs_device (device_id),
    CONSTRAINT library_blobs_blob FOREIGN KEY (blob_id) REFERENCES blobs (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Audit --------------------------------------------------------------------

-- Security-relevant events: login, failed login, refresh-token reuse, device
-- revocation, password change. ip holds 4 or 16 raw bytes (INET6_ATON form).
CREATE TABLE audit_events (
    id          BIGINT UNSIGNED NOT NULL AUTO_INCREMENT,
    user_id     BIGINT UNSIGNED NULL,
    device_id   BIGINT UNSIGNED NULL,
    event       VARCHAR(40) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    detail      JSON NULL,
    ip          VARBINARY(16) NULL,
    created_at  BIGINT NOT NULL,
    PRIMARY KEY (id),
    KEY audit_events_user (user_id, created_at),
    CONSTRAINT audit_events_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE SET NULL,
    CONSTRAINT audit_events_device FOREIGN KEY (device_id) REFERENCES devices (id) ON DELETE SET NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

INSERT INTO schema_migrations (version, applied_at)
VALUES (1, CAST(UNIX_TIMESTAMP(CURRENT_TIMESTAMP(3)) * 1000 AS UNSIGNED));
