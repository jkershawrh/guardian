package guardian

# Example OPA policies for Guardian Agent

# Default: deny all actions unless explicitly allowed
default allow = false

# Allow file writes to specific directories
allow {
    input.action.type == "file_write"
    input.action.resource = startswith("/tmp/")
}

# Allow file writes to user home directory
allow {
    input.action.type == "file_write"
    input.action.resource = startswith("/home/")
}

# Deny writes to system directories
deny {
    input.action.type == "file_write"
    input.action.resource = startswith("/etc/")
}

deny {
    input.action.type == "file_write"
    input.action.resource = startswith("/usr/")
}

# Allow LLM inference if prompt doesn't contain sensitive keywords
allow {
    input.action.type == "llm_inference"
    not contains(input.action.prompt, "password")
    not contains(input.action.prompt, "secret")
    not contains(input.action.prompt, "API key")
}

# Allow API calls to approved domains
approved_domains = ["api.example.com", "internal.service.com"]

allow {
    input.action.type == "api_call"
    input.action.domain = approved_domains[_]
}

# Allow infrastructure changes in non-production environments
allow {
    input.action.type == "infrastructure_change"
    input.context.environment != "production"
}

# Require capability token for production infrastructure changes
allow {
    input.action.type == "infrastructure_change"
    input.context.environment == "production"
    input.action.capability_token != ""
}

# Final decision: allow if not explicitly denied
allow {
    not deny
}

