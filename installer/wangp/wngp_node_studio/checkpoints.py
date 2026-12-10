def download(runtime, model_type):
    model = runtime.get_model_def(model_type)
    if model is None:
        raise ValueError(f"Unknown WanGP model: {model_type}")
    deps = runtime._get_dropdown_deps()
    dropdowns = runtime.model_dropdowns
    quantization, dtype = dropdowns._get_status_quantization_and_dtype(deps)

    for submodel in (1, 2) if "URLs2" in model else (1,):
        filename = deps.get_model_filename(
            model_type, quantization=quantization, dtype_policy=dtype, submodel_no=submodel,
        )
        runtime.download_models(filename or "", model_type, submodel_no=submodel, model_def=model)

    modules = deps.get_model_recursive_prop(model_type, "modules", return_list=True)
    module_dtype = deps.get_transformer_dtype(model_type, dtype)
    for module in modules:
        if isinstance(module, str):
            module = deps.get_model_recursive_prop(module, "modules", sub_prop_name="_list", return_list=True)
        if isinstance(module, dict):
            for submodel, key in [(1, "URLs"), (2, "URLs2")]:
                targets = module.get(key)
                if targets:
                    filename = deps.get_model_filename(model_type, quantization, module_dtype, URLs=targets)
                    runtime.download_models(filename, model_type, 1, submodel, model_def=model)
        else:
            filename = deps.get_model_filename(model_type, quantization, module_dtype, module_type=module)
            runtime.download_models(filename, model_type, 1, 0, model_def=model)

    encoder_urls = deps.get_model_recursive_prop(model_type, "text_encoder_URLs", return_list=True)
    if encoder_urls:
        encoder = deps.get_model_filename(
            model_type, quantization=deps.text_encoder_quantization, dtype_policy=dtype, URLs=encoder_urls,
        )
        if encoder:
            runtime.download_models(encoder, model_type, 2, -1, force_path=model.get("text_encoder_folder"), model_def=model)
