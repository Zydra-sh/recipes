---
maintainer: zydra
---

# Private chat AI

A chat AI that runs on the CPU inside your desktop; nothing you type leaves it.

Qwen3 1.7B (Apache 2.0, a 1.3 GB model) on [llama.cpp](https://github.com/ggml-org/llama.cpp), with a chat page and an OpenAI-style API at `http://127.0.0.1:8099/v1` for your scripts.

Launch it: `ssh -t zydra.sh launch local-llm`

Its page: https://zydra.sh/launch/local-llm/

Docs: https://github.com/ggml-org/llama.cpp/tree/master/tools/server
