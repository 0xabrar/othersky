use crate::cache::FILES;
use anyhow::{Context, Result, ensure};
use std::{path::Path, sync::Arc};
use tract_onnx::tract_hir::internal::DimLike;
use tract_onnx::{pb::TensorProto, prelude::*, tract_hir::infer::Factoid};
type Plan = TypedRunnableModel<TypedModel>;

pub struct Network {
    encoder: Plan,
    decoder: Plan,
    joiner: Plan,
    initial: Vec<Arc<Tensor>>,
    state: Vec<Arc<Tensor>>,
}

fn load(path: &Path) -> Result<(Plan, Vec<Arc<Tensor>>)> {
    let onnx = tract_onnx::onnx();
    let mut proto = onnx.proto_model_for_path(path)?;
    let graph = proto.graph.as_mut().context("Missing graph")?;
    // tract 0.22 infers negative Range lengths incorrectly. These relative
    // positions are fixed by the six encoder stages and the 16/64 chunk layout.
    let mut lengths = [16, 80, 8, 40, 4, 20, 2, 10, 4, 20, 8, 40].into_iter();
    for node in std::mem::take(&mut graph.node) {
        if node.op_type == "Range" {
            let len = lengths.next().context("Unexpected range")?;
            let mut values: Vec<i64> = (0..len).collect();
            if len < 20 {
                values.reverse()
            }
            graph.initializer.push(TensorProto {
                name: node.output.first().context("Missing output")?.clone(),
                dims: vec![len],
                data_type: 7,
                int64_data: values,
                ..Default::default()
            });
        } else if node.name == "/decoder/Cast" {
            // Token ids already arrive as i64. tract otherwise casts them to symbolic dimensions.
            let mut identity = node;
            identity.op_type = "Identity".into();
            identity.attribute.clear();
            graph.node.push(identity);
        } else {
            graph.node.push(node)
        }
    }
    let mut model = onnx.model_for_proto_model(&proto)?;
    let mut initial = Vec::new();
    for index in 0..model.inputs.len() {
        let input = model.input_fact(index)?;
        let dt = input
            .datum_type
            .concretize()
            .context("Missing input type")?;
        let shape: Vec<usize> = input
            .shape
            .dims()
            .map(|dim| {
                dim.concretize()
                    .and_then(|x| x.to_usize().ok())
                    .unwrap_or(1)
            })
            .collect();
        if index > 0 && model.inputs.len() > 2 {
            initial.push(Arc::new(Tensor::zero_dt(dt, &shape)?))
        }
        model.set_input_fact(index, InferenceFact::dt_shape(dt, shape))?;
    }
    Ok((model.into_optimized()?.into_runnable()?, initial))
}

impl Network {
    pub fn open(dir: &Path) -> Result<Self> {
        let (encoder, initial) = load(&dir.join(FILES[0]))?;
        let (decoder, _) = load(&dir.join(FILES[1]))?;
        let (joiner, _) = load(&dir.join(FILES[2]))?;
        Ok(Self {
            encoder,
            decoder,
            joiner,
            state: initial.clone(),
            initial,
        })
    }
    pub fn reset(&mut self) {
        self.state.clone_from(&self.initial)
    }
    pub fn encode(&mut self, frames: &[f32]) -> Result<TValue> {
        let mut inputs = tvec![Tensor::from_shape(&[1, 45, 80], frames)?.into()];
        inputs.extend(self.state.iter().cloned().map(TValue::Const));
        let mut outputs = self.encoder.run(inputs)?.into_iter();
        let audio = outputs.next().context("Missing audio")?;
        self.state = outputs.map(TValue::into_arc_tensor).collect();
        ensure!(self.state.len() == self.initial.len(), "Unexpected state");
        Ok(audio)
    }
    pub fn context(&self, ids: [i64; 2]) -> Result<Arc<Tensor>> {
        Ok(self
            .decoder
            .run(tvec![Tensor::from_shape(&[1, 2], &ids)?.into()])?
            .pop()
            .context("Missing context")?
            .into_arc_tensor())
    }
    pub fn scores(&self, audio: &[f32], context: &Arc<Tensor>) -> Result<TValue> {
        self.joiner
            .run(tvec![
                Tensor::from_shape(&[1, 320], audio)?.into(),
                TValue::Const(context.clone())
            ])?
            .pop()
            .context("Missing scores")
    }
}
