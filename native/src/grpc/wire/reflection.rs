use super::*;
use prost_reflect::{prost_types::FileDescriptorProto, DescriptorPool};
use std::collections::BTreeSet;
use tonic::{transport::Channel, Streaming};
use tonic_reflection::pb::v1::{
    server_reflection_request::MessageRequest, server_reflection_response::MessageResponse,
    ServerReflectionRequest, ServerReflectionResponse,
};

struct Reflection {
    outgoing: mpsc::Sender<ServerReflectionRequest>,
    replies: Streaming<ServerReflectionResponse>,
}

impl Reflection {
    async fn open(channel: Channel, request: &Request, version: &str) -> Result<Self> {
        let prefix = endpoint(&request.url)?
            .path()
            .trim_end_matches('/')
            .to_owned();
        let path =
            format!("{prefix}/grpc.reflection.{version}.ServerReflection/ServerReflectionInfo");
        let (outgoing, rx) = mpsc::channel(1);
        // Send the first query before waiting for response headers. Some servers
        // produce headers only after processing the first message.
        outgoing.try_send(query(MessageRequest::ListServices(String::new())))?;
        let mut call = tonic::Request::new(ReceiverStream::new(rx));
        *call.metadata_mut() = metadata(request)?;
        let mut client = Grpc::new(channel).accept_compressed(CompressionEncoding::Gzip);
        client.ready().await?;
        let replies = client
            .streaming(call, path.parse()?, tonic_prost::ProstCodec::default())
            .await?
            .into_inner();
        Ok(Self { outgoing, replies })
    }

    async fn next(&mut self) -> Result<MessageResponse> {
        match self
            .replies
            .message()
            .await?
            .and_then(|r| r.message_response)
        {
            Some(MessageResponse::ErrorResponse(e)) => {
                Err(Status::new(tonic::Code::from_i32(e.error_code), e.error_message).into())
            }
            Some(reply) => Ok(reply),
            None => bail!("Missing server reflection reply"),
        }
    }

    async fn methods(mut self) -> Result<Vec<Method>> {
        let MessageResponse::ListServicesResponse(list) = self.next().await? else {
            bail!("Expected the server's service list")
        };
        ensure!(list.service.len() <= 512, "Too many reflected services");
        let services: BTreeSet<_> = list
            .service
            .into_iter()
            .map(|s| s.name)
            .filter(|s| !s.starts_with("grpc.reflection."))
            .collect();
        let mut files = BTreeMap::new();
        let mut bytes = 0;
        for name in &services {
            self.outgoing
                .send(query(MessageRequest::FileContainingSymbol(name.clone())))
                .await?;
            let MessageResponse::FileDescriptorResponse(reply) = self.next().await? else {
                bail!("Expected descriptors for {name}")
            };
            for raw in reply.file_descriptor_proto {
                bytes += raw.len();
                ensure!(bytes <= 16 * 1024 * 1024, "Reflected schema exceeds 16 MiB");
                let file = FileDescriptorProto::decode(raw.as_slice())?;
                files.insert(file.name().to_owned(), file);
            }
        }
        tokio::task::spawn_blocking(move || {
            let mut pool = DescriptorPool::new();
            pool.add_file_descriptor_protos(files.into_values())?;
            let mut methods = Vec::new();
            for name in services {
                let service = pool
                    .get_service_by_name(&name)
                    .with_context(|| format!("No definition for {name}"))?;
                methods.extend(service.methods().map(Method::new));
            }
            ensure!(!methods.is_empty(), "The server reported no RPC methods");
            Ok(methods)
        })
        .await?
    }
}

fn query(message: MessageRequest) -> ServerReflectionRequest {
    ServerReflectionRequest {
        host: String::new(),
        message_request: Some(message),
    }
}

pub(in crate::grpc) async fn discover(
    request: &Request,
    client: bruno_http::Client,
) -> Result<Vec<Method>> {
    let channel = connect(endpoint(&request.url)?, client).await?;
    // v1alpha has the same protobuf wire format, with a different RPC path.
    let fetch = async |version: &str| {
        Reflection::open(channel.clone(), request, version)
            .await?
            .methods()
            .await
    };
    match fetch("v1").await {
        Err(error)
            if error
                .downcast_ref::<Status>()
                .is_some_and(|s| s.code() == tonic::Code::Unimplemented) =>
        {
            fetch("v1alpha").await
        }
        result => result,
    }
}
