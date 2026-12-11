use super::{validate_key, validate_size, MetadataTransport, MAX_PACKET_BYTES};
use crate::attachments::MAX_PDF_BYTES;
use opendal::{
    blocking, options, services, ErrorKind, HttpTransporter, OperationContext, Operator,
};
use opendal_http_transport_reqwest::ReqwestTransport;
use reqsign_aws_v4::StaticCredentialProvider;
use std::{
    io::{self, Read, Write},
    time::Duration,
};
use url::{Host, Url};
use uuid::Uuid;

pub struct RemoteMetadataTransport {
    operator: blocking::Operator,
    backend: Backend,
}

enum Backend {
    S3,
    WebDav,
}

impl RemoteMetadataTransport {
    /// Use within a Tokio runtime and run storage calls on a blocking thread.
    /// The caller supplies credentials explicitly.
    pub fn s3(
        endpoint: &str,
        bucket: &str,
        region: &str,
        access_id: &str,
        secret: &str,
    ) -> io::Result<Self> {
        let endpoint = parse_endpoint(endpoint)?;
        if [bucket, region, access_id, secret]
            .iter()
            .any(|value| value.trim().is_empty())
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "S3 存储桶、区域和访问凭据均为必填项。",
            ));
        }
        let service = services::S3::default()
            .endpoint(endpoint.as_str())
            .bucket(bucket)
            .region(region)
            .root("scholarflow-metadata/v1/")
            .credential_provider(StaticCredentialProvider::new(access_id, secret))
            .disable_config_load()
            .disable_ec2_metadata();
        let operator = Operator::new(service).map_err(storage_error)?;
        if !operator.info().capability().write_with_if_not_exists() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "S3 传输需要支持不可覆盖写入。",
            ));
        }
        Self::with_operator(operator, Backend::S3)
    }

    /// Uses an existing, dedicated collection and verifies `MOVE Overwrite: F`
    /// with synthetic objects before accepting metadata packets.
    pub fn webdav(endpoint: &str, username: &str, password: &str) -> io::Result<Self> {
        let endpoint = parse_endpoint(endpoint)?;
        if username.trim().is_empty() || password.is_empty() || username.contains(':') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "请填写有效的 WebDAV 用户名和密码。",
            ));
        }
        let service = services::Webdav::default()
            .endpoint(endpoint.as_str())
            .username(username)
            .password(password)
            .disable_create_dir(true);
        let operator = Operator::new(service).map_err(storage_error)?;
        if !operator.info().capability().rename_with_if_not_exists() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "WebDAV 传输需要支持不可覆盖移动。",
            ));
        }
        let transport = Self::with_operator(operator, Backend::WebDav)?;
        transport.check_webdav_precondition()?;
        Ok(transport)
    }

    fn with_operator(operator: Operator, backend: Backend) -> io::Result<Self> {
        opendal::install_default();
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(8))
            // A stalled connection fails after a minute without data, while a
            // large PDF on a slow link may take longer than that in total.
            .read_timeout(Duration::from_secs(60))
            .timeout(Duration::from_secs(30 * 60))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .map_err(|_| io::Error::other("无法初始化远端 HTTPS 客户端。"))?;
        let context = OperationContext::new()
            .with_http_transport(HttpTransporter::new(ReqwestTransport::new(client)));
        let operator =
            blocking::Operator::new(operator.with_context(context)).map_err(storage_error)?;
        Ok(Self { operator, backend })
    }

    fn check_webdav_precondition(&self) -> io::Result<()> {
        let key = format!(".scholarflow-probe-{}", Uuid::new_v4());
        let expected = b"ScholarFlow collection probe";
        let result = (|| {
            if !self.create_via_move(&key, expected)?
                || self.create_via_move(&key, b"rejected overwrite probe")?
                || self.read_bounded(&key)? != expected
            {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "WebDAV 端点无法保证同步包不会被覆盖。",
                ));
            }
            Ok(())
        })();
        let cleanup = self.operator.delete(&key).map_err(storage_error);
        result.and(cleanup)
    }

    fn create_via_move(&self, key: &str, data: &[u8]) -> io::Result<bool> {
        let draft = format!(".scholarflow-draft-{}", Uuid::new_v4());
        let rename = options::RenameOptions {
            if_not_exists: true,
        };
        let result = self
            .operator
            .write(&draft, data.to_vec())
            .and_then(|_| self.operator.rename_options(&draft, key, rename));
        if result.is_err() {
            // A failed or unacknowledged move may leave a draft. Listings ignore it.
            let _ = self.operator.delete(&draft);
        }
        create_result(result)
    }

    fn read_bounded(&self, key: &str) -> io::Result<Vec<u8>> {
        let bytes = self.read_limited(key, MAX_PACKET_BYTES)?;
        validate_size(bytes.len())?;
        Ok(bytes)
    }

    fn read_limited(&self, key: &str, limit: u64) -> io::Result<Vec<u8>> {
        let options = options::ReadOptions {
            limit: Some(limit + 1),
            ..Default::default()
        };
        let bytes = self
            .operator
            .read_options(key, options)
            .map_err(storage_error)?;
        if bytes.len() as u64 > limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "远端对象超过记录的大小",
            ));
        }
        Ok(bytes.to_vec())
    }

    fn create_object(&self, key: &str, data: Vec<u8>, content_type: &str) -> io::Result<bool> {
        match self.backend {
            Backend::S3 => {
                let options = options::WriteOptions {
                    if_not_exists: true,
                    content_type: Some(content_type.into()),
                    ..Default::default()
                };
                create_result(self.operator.write_options(key, data, options))
            }
            Backend::WebDav => self.create_via_move(key, &data),
        }
    }
}

impl MetadataTransport for RemoteMetadataTransport {
    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        validate_key(prefix)?;
        let entries = self.operator.list("/").map_err(storage_error)?;
        Ok(entries
            .into_iter()
            .filter_map(|entry| {
                let key = entry.path();
                (entry.metadata().is_file()
                    && key.starts_with(prefix)
                    && key.ends_with(".json")
                    && validate_key(key).is_ok())
                .then(|| key.to_owned())
            })
            .collect())
    }

    fn read(&self, key: &str) -> io::Result<Vec<u8>> {
        validate_key(key)?;
        self.read_bounded(key)
    }

    fn create(&mut self, key: &str, data: &[u8]) -> io::Result<bool> {
        validate_key(key)?;
        validate_size(data.len())?;
        self.create_object(key, data.to_vec(), "application/json")
    }

    fn create_blob(&mut self, key: &str, source: &mut dyn Read, length: u64) -> io::Result<bool> {
        validate_key(key)?;
        if length > MAX_PDF_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "附件超过同步大小上限",
            ));
        }
        let mut data = Vec::with_capacity(length as usize);
        source.take(length + 1).read_to_end(&mut data)?;
        if data.len() as u64 != length {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "附件长度与记录不一致",
            ));
        }
        self.create_object(key, data, "application/pdf")
    }

    fn read_blob(&self, key: &str, sink: &mut dyn Write, limit: u64) -> io::Result<u64> {
        validate_key(key)?;
        let limit = limit.min(MAX_PDF_BYTES);
        let reader = self
            .operator
            .reader(key)
            .and_then(|reader| reader.into_std_read(..))
            .map_err(storage_error)?;
        // Stream to the hashing sink; one byte past the limit marks an overlong object.
        let copied = io::copy(&mut reader.take(limit + 1), sink)?;
        if copied > limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "远端对象超过记录的大小",
            ));
        }
        Ok(copied)
    }
}

fn create_result<T>(result: opendal::Result<T>) -> io::Result<bool> {
    match result {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::ConditionNotMatch => Ok(false),
        Err(error) => Err(storage_error(error)),
    }
}

fn parse_endpoint(endpoint: &str) -> io::Result<Url> {
    Url::parse(endpoint)
        .ok()
        .filter(is_supported_endpoint)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "远端地址须使用 HTTPS 或本机测试地址，且不能包含凭据、查询或片段。",
            )
        })
}

fn is_supported_endpoint(endpoint: &Url) -> bool {
    let loopback = match endpoint.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        _ => false,
    };
    (endpoint.scheme() == "https" || (endpoint.scheme() == "http" && loopback))
        && endpoint.username().is_empty()
        && endpoint.password().is_none()
        && endpoint.query().is_none()
        && endpoint.fragment().is_none()
        && endpoint.host().is_some()
}

fn storage_error(error: opendal::Error) -> io::Error {
    let (kind, message) = match error.kind() {
        ErrorKind::PermissionDenied => (io::ErrorKind::PermissionDenied, "远端存储拒绝访问。"),
        ErrorKind::NotFound => (io::ErrorKind::NotFound, "远端目录、存储桶或同步包不存在。"),
        ErrorKind::Unsupported => (io::ErrorKind::Unsupported, "远端存储不支持此操作。"),
        ErrorKind::ConfigInvalid => (io::ErrorKind::InvalidInput, "远端存储配置无效。"),
        ErrorKind::RateLimited | ErrorKind::Conflict => {
            (io::ErrorKind::WouldBlock, "远端存储繁忙，请稍后重试。")
        }
        _ => (io::ErrorKind::Other, "远端传输失败。请检查网络和端点配置。"),
    };
    // A remote error may include a signed URI, credentials, or echoed request data.
    io::Error::new(kind, message)
}
