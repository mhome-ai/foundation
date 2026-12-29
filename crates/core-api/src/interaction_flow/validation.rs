use super::*;
use std::collections::HashSet;

impl InteractionFlowDefinition {
    pub fn validate(&self) -> Result<(), FlowValidationError> {
        if self.protocol_version != PROTOCOL_VERSION {
            return Err(FlowValidationError::new(
                "unsupported interaction-flow protocol version",
            ));
        }
        require_identifier("flow id", &self.flow_id)?;
        require_identifier("start step id", &self.start_step_id)?;
        if self.steps.is_empty() || self.steps.len() > MAX_STEPS {
            return Err(FlowValidationError::new(
                "interaction-flow step count is out of bounds",
            ));
        }
        if self.resolvers.len() > MAX_RESOLVERS {
            return Err(FlowValidationError::new(
                "interaction-flow resolver count is out of bounds",
            ));
        }
        if !self.steps.contains_key(&self.start_step_id) {
            return Err(FlowValidationError::new(
                "interaction-flow start step does not exist",
            ));
        }

        let inputs = self.inputs()?;
        let producers = self.producers(&inputs)?;
        let known = |name: &str| {
            is_builtin(name) || inputs.contains_key(name) || producers.contains_key(name)
        };
        for resolver in self.resolvers.values() {
            validate_handler(&resolver.handler, &known)?;
        }
        for step in self.steps.values() {
            if let FlowTransition::Submit { action } = &step.transition {
                validate_handler(&action.handler, &known)?;
            }
            self.validate_targets(&step.transition)?;
        }
        for handler in [
            &self.lifecycle.complete,
            &self.lifecycle.cancel,
            &self.lifecycle.expire,
        ]
        .into_iter()
        .flatten()
        {
            validate_handler(handler, &known)?;
        }

        // Only data dependencies must be acyclic. Navigation may revisit a step.
        let order = dependency_order(&producers)?;
        // A saved submit output is a leaf. Only resolvers run while rendering.
        let dependent_resolvers = |roots: HashSet<&str>| {
            let mut result = HashSet::new();
            for &name in &order {
                if let Some(resolver) = self.resolvers.get(name) {
                    if dependencies(&resolver.handler)
                        .any(|dep| roots.contains(dep) || result.contains(dep))
                    {
                        result.insert(name);
                    }
                }
            }
            result
        };
        let mut projection = Projection {
            inputs,
            producers,
            forbidden: HashSet::new(),
            forbidden_sensitive: HashSet::new(),
        };
        if let Some(summary) = self.confirm.as_ref().and_then(|c| c.summary.as_ref()) {
            validate_title(&summary.title)?;
            projection.displays(&summary.items)?;
            let reads = self.page_reads();
            for item in &summary.items {
                let name = item.value_ref.root.as_str();
                if projection.inputs.get(name).is_some_and(|f| f.repeat)
                    || (self.resolvers.contains_key(name) && !reads.contains(name))
                {
                    return Err(FlowValidationError::new(format!(
                        "interaction-flow summary needs an existing single public value: {name}"
                    )));
                }
            }
        }
        for step in self.steps.values() {
            projection.forbidden.clear();
            projection.forbidden_sensitive.clear();
            if let FlowTransition::Submit { action } = &step.transition {
                if let Some(output) = &action.save_as {
                    // A stored output is a leaf at hydration time. Never hydrate
                    // this step through a resolver which requires its own result.
                    projection.forbidden = dependent_resolvers(HashSet::from([output.as_str()]));
                    projection.forbidden.insert(output);
                }
            }
            if let FlowStepContent::Form { form, .. } = &step.content {
                let sensitive: HashSet<_> = form
                    .fields
                    .iter()
                    .filter(|field| field.is_sensitive())
                    .map(|field| field.var.as_str())
                    .collect();
                if !sensitive.is_empty() {
                    projection.forbidden_sensitive = dependent_resolvers(sensitive);
                }
                self.validate_option_dependencies(form)?;
            }
            projection.step(step)?;
        }
        Ok(())
    }

    /// Confirmation is a projection, never a reason to run a handler.
    fn page_reads(&self) -> HashSet<&str> {
        let mut pending = Vec::new();
        for step in self.steps.values() {
            let presentation = step.presentation();
            pending.extend(
                presentation
                    .displays
                    .iter()
                    .map(|d| d.value_ref.root.as_str()),
            );
            for media in &presentation.media {
                if let FlowMediaItem::Ephemeral { value_ref, .. } = media {
                    pending.push(&value_ref.root);
                }
            }
            match &step.content {
                FlowStepContent::Form { form, .. } => {
                    for field in &form.fields {
                        for source in [&field.default_value_ref, &field.options_ref]
                            .into_iter()
                            .flatten()
                        {
                            pending.push(&source.root);
                        }
                    }
                }
                FlowStepContent::ExternalAuth {
                    authorization_url_ref,
                    ..
                } => pending.push(&authorization_url_ref.root),
            }
            if let FlowTransition::Submit { action } = &step.transition {
                pending.extend(dependencies(&action.handler));
            }
        }
        let mut seen = HashSet::new();
        while let Some(name) = pending.pop() {
            if seen.insert(name) {
                if let Some(resolver) = self.resolvers.get(name) {
                    pending.extend(dependencies(&resolver.handler));
                }
            }
        }
        seen
    }

    /// A select must load its options before its own choice is valid.
    /// Only the current form participates. A stored action result is a leaf.
    fn validate_option_dependencies(&self, form: &FlowForm) -> Result<(), FlowValidationError> {
        let fields: HashMap<_, _> = form.fields.iter().map(|f| (f.var.as_str(), f)).collect();
        for field in form
            .fields
            .iter()
            .filter(|f| f.control == FlowFieldControl::Select)
        {
            let Some(source) = &field.options_ref else {
                continue;
            };
            let mut seen = HashSet::new();
            let mut pending = vec![source.root.as_str()];
            while let Some(name) = pending.pop() {
                if name == field.var.as_str() {
                    return Err(FlowValidationError::new(format!(
                        "interaction-flow select option dependency cycle: {}",
                        field.var
                    )));
                }
                if !seen.insert(name) {
                    continue;
                }
                if let Some(resolver) = self.resolvers.get(name) {
                    pending.extend(dependencies(&resolver.handler));
                } else if let Some(input) = fields.get(name) {
                    if let Some(default) = &input.default_value_ref {
                        pending.push(default.root.as_str());
                    }
                    // Text suggestions do not constrain what the user may type.
                    if input.control == FlowFieldControl::Select {
                        if let Some(options) = &input.options_ref {
                            pending.push(options.root.as_str());
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn inputs(&self) -> Result<HashMap<&str, &FlowFormField>, FlowValidationError> {
        let mut inputs: HashMap<&str, &FlowFormField> = HashMap::new();
        for (step_key, step) in &self.steps {
            require_identifier("step id", step_key)?;
            if step_key.contains('.') {
                return Err(FlowValidationError::new(
                    "interaction-flow step id cannot contain a dot",
                ));
            }
            if step.id != *step_key {
                return Err(FlowValidationError::new(
                    "interaction-flow step key/id mismatch",
                ));
            }
            validate_presentation(step.presentation())?;
            if let FlowStepContent::Form { form, .. } = &step.content {
                if form.fields.len() > MAX_FIELDS_PER_STEP {
                    return Err(FlowValidationError::new(
                        "interaction-flow field count is out of bounds",
                    ));
                }
                let mut step_inputs = HashSet::new();
                for field in &form.fields {
                    require_variable("input variable", &field.var)?;
                    if is_reserved(&field.var) || !step_inputs.insert(field.var.as_str()) {
                        return Err(FlowValidationError::new(format!(
                            "duplicate or reserved interaction-flow input variable: {}",
                            field.var
                        )));
                    }
                    validate_field_shape(field)?;
                    if let Some(other) = inputs.insert(&field.var, field) {
                        if other.value_type != field.value_type
                            || other.repeat != field.repeat
                            || other.is_sensitive() != field.is_sensitive()
                        {
                            return Err(FlowValidationError::new(format!(
                                "interaction-flow input changes type, cardinality or sensitivity: {}",
                                field.var
                            )));
                        }
                    }
                }
            }
        }
        Ok(inputs)
    }

    fn producers(
        &self,
        inputs: &HashMap<&str, &FlowFormField>,
    ) -> Result<HashMap<&str, Producer<'_>>, FlowValidationError> {
        let mut producers = HashMap::new();
        for (name, resolver) in &self.resolvers {
            if resolver.output_var != *name {
                return Err(FlowValidationError::new(
                    "interaction-flow resolver key/output mismatch",
                ));
            }
            producers.insert(
                name.as_str(),
                Producer {
                    handler: &resolver.handler,
                    public: &resolver.public,
                    media: &resolver.ephemeral_media,
                },
            );
        }
        for step in self.steps.values() {
            let FlowTransition::Submit { action } = &step.transition else {
                continue;
            };
            if let Some(label) = &action.label {
                require_text("submit label", label, 128)?;
            }
            if let Some(name) = &action.save_as {
                let producer = Producer {
                    handler: &action.handler,
                    public: &action.public,
                    media: &action.ephemeral_media,
                };
                if producers.insert(name, producer).is_some() {
                    return Err(FlowValidationError::new(format!(
                        "duplicate interaction-flow output: {name}"
                    )));
                }
            } else if !action.public.is_empty() || !action.ephemeral_media.is_empty() {
                return Err(FlowValidationError::new(
                    "submit projections require saveAs",
                ));
            }
        }
        for (&name, producer) in &producers {
            require_variable("producer output", name)?;
            if is_reserved(name) || inputs.contains_key(name) {
                return Err(FlowValidationError::new(format!(
                    "duplicate or reserved interaction-flow output: {name}"
                )));
            }
            producer.validate_paths()?;
        }
        Ok(producers)
    }

    fn validate_targets(&self, transition: &FlowTransition) -> Result<(), FlowValidationError> {
        let check = |id: &str| {
            if self.steps.contains_key(id) {
                Ok(())
            } else {
                Err(FlowValidationError::new(format!(
                    "unknown interaction-flow step: {id}"
                )))
            }
        };
        match transition {
            FlowTransition::Step { step_id, .. } => check(step_id)?,
            FlowTransition::Finish { .. } => {}
            FlowTransition::Submit { action } => match &action.routing {
                FlowSubmitRouting::Then { target } => {
                    if let FlowTransitionTarget::Step { step_id, .. } = target {
                        check(step_id)?;
                    }
                }
                FlowSubmitRouting::Outcomes { outcomes } => {
                    if !(1..=MAX_OUTCOMES).contains(&outcomes.len()) {
                        return Err(FlowValidationError::new(
                            "interaction-flow outcome count is out of bounds",
                        ));
                    }
                    for (key, target) in outcomes {
                        if !is_identifier(key) {
                            return Err(FlowValidationError::new(
                                "invalid interaction-flow outcome name",
                            ));
                        }
                        if let FlowOutcomeTarget::Step { step_id, .. } = target {
                            check(step_id)?;
                        }
                    }
                }
            },
        }
        Ok(())
    }
}

struct Producer<'a> {
    handler: &'a FlowHandler,
    public: &'a [String],
    media: &'a [String],
}

impl Producer<'_> {
    fn validate_paths(&self) -> Result<(), FlowValidationError> {
        if self.public.len() > MAX_PUBLIC_PATHS || self.media.len() > MAX_EPHEMERAL_MEDIA_PATHS {
            return Err(FlowValidationError::new(
                "too many interaction-flow projection paths",
            ));
        }
        let mut seen = HashSet::new();
        for path in self.public.iter().chain(self.media) {
            if path.split('.').count() > MAX_VALUE_REF_PATH
                || !path.split('.').all(is_identifier)
                || !seen.insert(path)
            {
                return Err(FlowValidationError::new(
                    "invalid or duplicate interaction-flow projection path",
                ));
            }
        }
        Ok(())
    }
}

struct Projection<'a> {
    inputs: HashMap<&'a str, &'a FlowFormField>,
    producers: HashMap<&'a str, Producer<'a>>,
    forbidden: HashSet<&'a str>,
    forbidden_sensitive: HashSet<&'a str>,
}

#[derive(Clone, Copy)]
enum Usage {
    Public,
    Media,
    Options,
}

impl Projection<'_> {
    fn check(&self, reference: &FlowValueRef, usage: Usage) -> Result<(), FlowValidationError> {
        validate_ref(reference, &|root| {
            self.inputs.contains_key(root) || self.producers.contains_key(root)
        })?;
        let root = reference.root.as_str();
        if self.forbidden.contains(root) {
            return Err(FlowValidationError::new(
                "interaction-flow step depends on its own submit output",
            ));
        }
        if self.forbidden_sensitive.contains(root) {
            return Err(FlowValidationError::new(
                "interaction-flow step resolver cannot depend on a sensitive input from the same step",
            ));
        }
        let allowed = if let Some(field) = self.inputs.get(root) {
            matches!(usage, Usage::Public) && !field.is_sensitive() && reference.path.is_empty()
        } else {
            let producer = &self.producers[root];
            match usage {
                Usage::Public => producer.public.contains(&reference.path.join(".")),
                Usage::Media => producer.media.contains(&reference.path.join(".")),
                // Core projects label/value pairs and validates runtime option types.
                Usage::Options => true,
            }
        };
        if !allowed {
            return Err(FlowValidationError::new(format!(
                "interaction-flow projection is not allowed: {root}"
            )));
        }
        Ok(())
    }

    fn displays(&self, items: &[FlowDisplayItem]) -> Result<(), FlowValidationError> {
        if items.len() > MAX_DISPLAYS_PER_STEP {
            return Err(FlowValidationError::new(
                "too many interaction-flow display items",
            ));
        }
        for item in items {
            require_text("display label", &item.label, MAX_LABEL_CHARS)?;
            self.check(&item.value_ref, Usage::Public)?;
        }
        Ok(())
    }

    fn step(&self, step: &InteractionFlowStep) -> Result<(), FlowValidationError> {
        let presentation = step.presentation();
        self.displays(&presentation.displays)?;
        for item in &presentation.media {
            if let FlowMediaItem::Ephemeral { value_ref, .. } = item {
                self.check(value_ref, Usage::Media)?;
            }
        }
        match &step.content {
            FlowStepContent::Form { form, .. } => {
                for field in &form.fields {
                    if let Some(reference) = &field.default_value_ref {
                        self.check(reference, Usage::Public)?;
                        if self
                            .inputs
                            .get(reference.root.as_str())
                            .is_some_and(|source| {
                                source.repeat != field.repeat
                                    || source.value_type != field.value_type
                            })
                        {
                            return Err(FlowValidationError::new(format!(
                                "incompatible interaction-flow default source: {}",
                                field.var
                            )));
                        }
                    }
                    if let Some(reference) = &field.options_ref {
                        self.check(reference, Usage::Options)?;
                    }
                }
            }
            FlowStepContent::ExternalAuth {
                authorization_url_ref,
                poll_after_ms,
                completion_mode,
                ..
            } => {
                self.check(authorization_url_ref, Usage::Public)?;
                if poll_after_ms.is_some_and(|ms| !(250..=60_000).contains(&ms))
                    || (*completion_mode == ExternalAuthCompletionMode::Poll
                        && poll_after_ms.is_none())
                {
                    return Err(FlowValidationError::new(
                        "external-auth polling requires pollAfterMs between 250 and 60000",
                    ));
                }
            }
        }
        Ok(())
    }
}

fn require_text(kind: &str, text: &str, max: usize) -> Result<(), FlowValidationError> {
    if text.trim().is_empty() || text.chars().count() > max {
        return Err(FlowValidationError::new(format!(
            "invalid interaction-flow {kind}"
        )));
    }
    Ok(())
}

fn validate_title(title: &Option<String>) -> Result<(), FlowValidationError> {
    if title
        .as_ref()
        .is_some_and(|s| s.chars().count() > MAX_TITLE_CHARS)
    {
        return Err(FlowValidationError::new(
            "interaction-flow title is too long",
        ));
    }
    Ok(())
}

fn valid_asset(src: &str) -> bool {
    if src.chars().count() > 2048
        || src.contains('\\')
        || src.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    if let Some(path) = src.strip_prefix("asset:") {
        return !path.contains("..")
            && path.split('/').all(|part| {
                !part.is_empty()
                    && !part.starts_with('.')
                    && part
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            })
            && path.rsplit('/').next().is_some_and(|file| {
                file.len() > 4 && (file.ends_with(".png") || file.ends_with(".svg"))
            });
    }
    src.starts_with("https://")
        && src.parse::<http::Uri>().is_ok_and(|uri| {
            uri.host().is_some_and(|host| !host.is_empty())
                && uri.authority().is_some_and(|a| !a.as_str().contains('@'))
        })
}

fn validate_presentation(presentation: &FlowPresentation) -> Result<(), FlowValidationError> {
    validate_title(&presentation.title)?;
    if let Some(body) = &presentation.body {
        let tags = body.split('<').skip(1).any(|tail| {
            !tail.starts_with("https://")
                && !tail.starts_with("http://")
                && tail.starts_with(|c: char| {
                    c.is_ascii_alphabetic() || matches!(c, '_' | '/' | '>' | '$')
                })
        });
        if body.chars().count() > MAX_BODY_CHARS
            || tags
            || body
                .split("{{")
                .skip(1)
                .any(|part| part.trim_start().starts_with('$'))
        {
            return Err(FlowValidationError::new(
                "interaction-flow body must be bounded plain Markdown",
            ));
        }
    }
    if presentation.media.len() > MAX_MEDIA_PER_STEP {
        return Err(FlowValidationError::new(
            "too many interaction-flow media items",
        ));
    }
    for item in &presentation.media {
        let alt = match item {
            FlowMediaItem::Asset { src, alt } => {
                if !valid_asset(src) {
                    return Err(FlowValidationError::new(
                        "invalid interaction-flow asset source",
                    ));
                }
                alt
            }
            FlowMediaItem::Ephemeral { alt, .. } => alt,
        };
        require_text("media alt", alt, 1024)?;
    }
    Ok(())
}

fn validate_field_shape(field: &FlowFormField) -> Result<(), FlowValidationError> {
    if field
        .label
        .as_ref()
        .is_some_and(|value| value.chars().count() > MAX_LABEL_CHARS)
        || [&field.help, &field.empty_text, &field.error_text]
            .into_iter()
            .flatten()
            .any(|value| value.chars().count() > MAX_FIELD_TEXT_CHARS)
        || field
            .min_rows
            .is_some_and(|value| value == 0 || value > MAX_MIN_ROWS)
        || field
            .options
            .as_ref()
            .is_some_and(|options| options.len() > MAX_OPTIONS)
    {
        return Err(FlowValidationError::new(format!(
            "interaction-flow field metadata is out of bounds: {}",
            field.var
        )));
    }
    let compatible = matches!(
        (field.value_type, field.control),
        (FlowFieldValueType::String, FlowFieldControl::Text)
            | (FlowFieldValueType::String, FlowFieldControl::Password)
            | (FlowFieldValueType::String, FlowFieldControl::LongText)
            | (FlowFieldValueType::String, FlowFieldControl::Select)
            | (FlowFieldValueType::Boolean, FlowFieldControl::Boolean)
    );
    if !compatible {
        return Err(FlowValidationError::new(format!(
            "interaction-flow field has incompatible value type and control: {}",
            field.var
        )));
    }
    if field.repeat
        && !matches!(
            field.control,
            FlowFieldControl::Text | FlowFieldControl::Password | FlowFieldControl::LongText
        )
    {
        return Err(FlowValidationError::new(format!(
            "interaction-flow field control cannot repeat: {}",
            field.var
        )));
    }
    if field.default_value.is_some() && field.default_value_ref.is_some() {
        return Err(FlowValidationError::new(format!(
            "interaction-flow field has two default sources: {}",
            field.var
        )));
    }
    if field.is_sensitive()
        && (field.default_value.is_some() || field.default_value_ref.is_some() || field.read_only)
    {
        return Err(FlowValidationError::new(format!(
            "interaction-flow sensitive fields cannot have defaults or be read-only: {}",
            field.var
        )));
    }
    if field.options.is_some() && field.options_ref.is_some() {
        return Err(FlowValidationError::new(format!(
            "interaction-flow field has two option sources: {}",
            field.var
        )));
    }
    let has_options = field.options.is_some() || field.options_ref.is_some();
    if !has_options
        && (field.control == FlowFieldControl::Select
            || field.empty_text.is_some()
            || field.error_text.is_some())
    {
        return Err(FlowValidationError::new(format!(
            "interaction-flow select or discovery guidance requires options: {}",
            field.var
        )));
    }
    if has_options
        && !matches!(
            field.control,
            FlowFieldControl::Text | FlowFieldControl::Select
        )
    {
        return Err(FlowValidationError::new(format!(
            "interaction-flow options require text or select: {}",
            field.var
        )));
    }
    if field.min_rows.is_some() && !matches!(field.control, FlowFieldControl::LongText) {
        return Err(FlowValidationError::new(format!(
            "interaction-flow minRows requires a long-text control: {}",
            field.var
        )));
    }
    if let Some(default) = &field.default_value {
        validate_static_default(field, default)?;
        if let (FlowFieldControl::Select, Some(options)) = (field.control, &field.options) {
            if !options
                .iter()
                .any(|option| option_value(option) == Some(default))
            {
                return Err(FlowValidationError::new(format!(
                    "interaction-flow default is not in static options: {}",
                    field.var
                )));
            }
        }
    }
    if let Some(options) = &field.options {
        if field.required && field.control == FlowFieldControl::Select && options.is_empty() {
            return Err(FlowValidationError::new(format!(
                "Required select has no choices: {}",
                field.var
            )));
        }
        let mut values = HashSet::new();
        for option in options {
            let value = option_value(option).ok_or_else(|| {
                FlowValidationError::new(format!(
                    "interaction-flow option has an invalid shape: {}",
                    field.var
                ))
            })?;
            validate_static_scalar(field, value, "option")?;
            if value.as_str().is_some_and(|v| v.trim().is_empty()) || !values.insert(value) {
                return Err(FlowValidationError::new(format!(
                    "invalid or duplicate interaction-flow option: {}",
                    field.var
                )));
            }
        }
    }
    Ok(())
}

fn validate_static_default(
    field: &FlowFormField,
    value: &Value,
) -> Result<(), FlowValidationError> {
    if field.repeat {
        let values = value.as_array().ok_or_else(|| {
            FlowValidationError::new(format!(
                "interaction-flow repeat default must be an array: {}",
                field.var
            ))
        })?;
        for value in values {
            validate_static_scalar(field, value, "default")?;
        }
    } else {
        validate_static_scalar(field, value, "default")?;
    }
    Ok(())
}

fn validate_static_scalar(
    field: &FlowFormField,
    value: &Value,
    kind: &str,
) -> Result<(), FlowValidationError> {
    let valid = match field.value_type {
        FlowFieldValueType::String => value.is_string(),
        FlowFieldValueType::Boolean => value.is_boolean(),
    };
    if !valid {
        return Err(FlowValidationError::new(format!(
            "interaction-flow {kind} has the wrong type: {}",
            field.var
        )));
    }
    Ok(())
}

fn option_value(option: &Value) -> Option<&Value> {
    let Value::Object(object) = option else {
        return Some(option);
    };
    if object.get("label").is_some_and(|label| !label.is_string()) {
        return None;
    }
    object.get("value")
}

fn validate_handler(
    handler: &FlowHandler,
    known: &impl Fn(&str) -> bool,
) -> Result<(), FlowValidationError> {
    require_identifier("handler operation", &handler.operation)?;
    if handler.args.len() > MAX_HANDLER_ARGS {
        return Err(FlowValidationError::new(
            "interaction-flow handler argument count is out of bounds",
        ));
    }
    for argument in &handler.args {
        if let FlowArgument::Ref { value_ref } = argument {
            validate_ref(value_ref, known)?;
        }
    }
    Ok(())
}

fn validate_ref(
    value_ref: &FlowValueRef,
    known: &impl Fn(&str) -> bool,
) -> Result<(), FlowValidationError> {
    require_variable("value reference", &value_ref.root)?;
    if !known(&value_ref.root)
        || value_ref.path.len() > MAX_VALUE_REF_PATH
        || value_ref.path.iter().any(|part| !is_identifier(part))
    {
        return Err(FlowValidationError::new(format!(
            "unknown or invalid interaction-flow value reference: {}",
            value_ref.root
        )));
    }
    Ok(())
}

fn dependencies(handler: &FlowHandler) -> impl Iterator<Item = &str> {
    handler.args.iter().filter_map(|arg| match arg {
        FlowArgument::Ref { value_ref } => Some(value_ref.root.as_str()),
        FlowArgument::Value { .. } => None,
    })
}

fn dependency_order<'a>(
    producers: &HashMap<&'a str, Producer<'a>>,
) -> Result<Vec<&'a str>, FlowValidationError> {
    fn visit<'a>(
        name: &'a str,
        producers: &HashMap<&'a str, Producer<'a>>,
        visiting: &mut HashSet<&'a str>,
        visited: &mut HashSet<&'a str>,
        order: &mut Vec<&'a str>,
    ) -> Result<(), FlowValidationError> {
        if visited.contains(name) {
            return Ok(());
        }
        if !visiting.insert(name) {
            return Err(FlowValidationError::new(
                "interaction-flow producer dependency cycle",
            ));
        }
        for dependency in dependencies(producers[name].handler) {
            if producers.contains_key(dependency) {
                visit(dependency, producers, visiting, visited, order)?;
            }
        }
        visiting.remove(name);
        visited.insert(name);
        order.push(name);
        Ok(())
    }

    let mut visiting = HashSet::new();
    let mut visited = HashSet::new();
    let mut order = Vec::new();
    for name in producers.keys() {
        visit(name, producers, &mut visiting, &mut visited, &mut order)?;
    }
    Ok(order)
}

fn require_identifier(kind: &str, value: &str) -> Result<(), FlowValidationError> {
    if value.is_empty()
        || value.len() > 128
        || !value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.' | '/')
        })
    {
        return Err(FlowValidationError::new(format!(
            "invalid interaction-flow {kind}: {value}"
        )));
    }
    Ok(())
}

fn require_variable(kind: &str, value: &str) -> Result<(), FlowValidationError> {
    let Some(name) = value.strip_prefix('$') else {
        return Err(FlowValidationError::new(format!(
            "invalid interaction-flow {kind}: {value}"
        )));
    };
    if name.is_empty()
        || name.len() > 127
        || !name
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_alphabetic() || character == '_')
        || !name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        return Err(FlowValidationError::new(format!(
            "invalid interaction-flow {kind}: {value}"
        )));
    }
    Ok(())
}

fn is_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_alphabetic() || character == '_')
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
}

fn is_reserved(value: &str) -> bool {
    matches!(value, "$env" | "$context")
}

fn is_builtin(value: &str) -> bool {
    value == "$context"
}
