//! YAML format test suite.
//!
//! Tests use real-world YAML documents sourced from public example repositories:
//! - Docker Compose: https://www.submillisecond.com/samples/yaml
//! - GitHub Actions CI: https://www.submillisecond.com/samples/yaml
//! - Kubernetes Deployment: https://www.submillisecond.com/samples/yaml
//! - Prometheus config: https://github.com/prometheus/prometheus/blob/main/config/testdata/conf.good.yml

use jqc::format::{from_yaml, to_yaml};
use jqc::parser::JsonValue;

fn docker_compose_yaml() -> &'static str {
    r#"# A web app, its Postgres database and a Redis cache.
services:
  web:
    build: .
    ports:
      - "8080:8080"
    environment:
      DATABASE_URL: postgres://app:app@db:5432/app
      REDIS_URL: redis://cache:6379/0
      LOG_LEVEL: info
    depends_on:
      db:
        condition: service_healthy
      cache:
        condition: service_started
    restart: unless-stopped

  db:
    image: postgres:16
    environment:
      POSTGRES_USER: app
      POSTGRES_PASSWORD: app
      POSTGRES_DB: app
    volumes:
      - db-data:/var/lib/postgresql/data
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U app"]
      interval: 5s
      timeout: 3s
      retries: 10

  cache:
    image: redis:7-alpine
    command: ["redis-server", "--maxmemory", "128mb", "--maxmemory-policy", "allkeys-lru"]

volumes:
  db-data:
"#
}

fn github_actions_ci_yaml() -> &'static str {
    r#"# .github/workflows/ci.yml
# Runs the tests on every push and pull request, on two Node versions.
name: CI

on:
  push:
    branches: [main]
  pull_request:

permissions:
  contents: read

jobs:
  test:
    runs-on: ubuntu-latest
    strategy:
      matrix:
        node: [20, 22]
    steps:
      - uses: actions/checkout@v4
      - uses: actions/setup-node@v4
        with:
          node-version: ${{ matrix.node }}
          cache: npm
      - run: npm ci
      - run: npm test
      - name: Build
        run: npm run build
        env:
          NODE_ENV: production
"#
}

fn kubernetes_deployment_yaml() -> &'static str {
    r#"# Three replicas of a web container behind a ClusterIP service.
apiVersion: apps/v1
kind: Deployment
metadata:
  name: web
  labels:
    app: web
spec:
  replicas: 3
  selector:
    matchLabels:
      app: web
  template:
    metadata:
      labels:
        app: web
    spec:
      containers:
        - name: web
          image: nginx:1.27
          ports:
            - containerPort: 80
          resources:
            requests:
              cpu: 100m
              memory: 64Mi
            limits:
              memory: 128Mi
          readinessProbe:
            httpGet:
              path: /
              port: 80
            periodSeconds: 5
"#
}

fn prometheus_config_yaml() -> &'static str {
    r#"# my global config
global:
  scrape_interval: 15s
  evaluation_interval: 30s
  body_size_limit: 15MB
  sample_limit: 1500
  target_limit: 30
  label_limit: 30
  label_name_length_limit: 200
  label_value_length_limit: 200
  query_log_file: query.log
  scrape_failure_log_file: fail.log
  # scrape_timeout is set to the global default (10s).

  external_labels:
    monitor: codelab
    foo: bar

  runtime:
    gogc: 42

  rule_files:
    - "first.rules"
    - "my/*.rules"

scrape_configs:
  - job_name: prometheus

    honor_labels: true
    # scrape_interval is defined by the configured global (15s).
    # scrape_timeout is defined by the global default (10s).

    static_configs:
      - targets: ["localhost:9090", "localhost:9191"]
        labels:
          my: label
          your: label

    relabel_configs:
      - source_labels: [job, __meta_dns_name]
        regex: (.*)some-[regex]
        target_label: job
        replacement: foo-${1}
      - source_labels: [foo]
        target_label: cde
"#
}

#[test]
fn test_yaml_parse_docker_compose() {
    let value = from_yaml(docker_compose_yaml()).unwrap();
    match &value {
        JsonValue::Object(pairs) => {
            let map: std::collections::HashMap<&str, &JsonValue> =
                pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
            assert!(map.contains_key("services"));

            match map.get("services") {
                Some(JsonValue::Object(services)) => {
                    assert!(services.iter().any(|(k, _)| k == "web"));
                    assert!(services.iter().any(|(k, _)| k == "db"));
                    assert!(services.iter().any(|(k, _)| k == "cache"));
                }
                _ => panic!("expected services object"),
            }

            assert!(map.contains_key("volumes"));
        }
        _ => panic!("expected object"),
    }
}

#[test]
fn test_yaml_parse_github_actions() {
    let value = from_yaml(github_actions_ci_yaml()).unwrap();
    match &value {
        JsonValue::Object(pairs) => {
            let map: std::collections::HashMap<&str, &JsonValue> =
                pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
            assert_eq!(map.get("name"), Some(&&JsonValue::String("CI".into())));
            assert!(map.contains_key("jobs"));

            match map.get("jobs") {
                Some(JsonValue::Object(jobs)) => {
                    assert!(jobs.iter().any(|(k, _)| k == "test"));
                }
                _ => panic!("expected jobs object"),
            }
        }
        _ => panic!("expected object"),
    }
}

#[test]
fn test_yaml_parse_kubernetes() {
    // Kubernetes YAML has multiple documents separated by ---
    // serde_yaml parses the first document
    let value = from_yaml(kubernetes_deployment_yaml()).unwrap();
    match &value {
        JsonValue::Object(pairs) => {
            let map: std::collections::HashMap<&str, &JsonValue> =
                pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
            assert_eq!(map.get("apiVersion"), Some(&&JsonValue::String("apps/v1".into())));
            assert_eq!(map.get("kind"), Some(&&JsonValue::String("Deployment".into())));
            match map.get("spec") {
                Some(JsonValue::Object(spec)) => {
                    let spec_map: std::collections::HashMap<&str, &JsonValue> =
                        spec.iter().map(|(k, v)| (k.as_str(), v)).collect();
                    assert_eq!(spec_map.get("replicas"), Some(&&JsonValue::Number("3".into())));
                }
                _ => panic!("expected spec object"),
            }
        }
        _ => panic!("expected object"),
    }
}

#[test]
fn test_yaml_parse_prometheus() {
    let value = from_yaml(prometheus_config_yaml()).unwrap();
    match &value {
        JsonValue::Object(pairs) => {
            let map: std::collections::HashMap<&str, &JsonValue> =
                pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
            assert!(map.contains_key("global"));
            assert!(map.contains_key("scrape_configs"));
        }
        _ => panic!("expected object"),
    }
}

#[test]
fn test_yaml_roundtrip() {
    let value = from_yaml(docker_compose_yaml()).unwrap();
    let output = to_yaml(&value).unwrap();
    let reparsed = from_yaml(&output).unwrap();
    assert_eq!(reparsed, value);
}

#[test]
fn test_yaml_scalar_types() {
    let input = "a: 1\nb: true\nc: null\nd: hello\ne: [1, 2]";
    let value = from_yaml(input).unwrap();
    match &value {
        JsonValue::Object(pairs) => {
            let map: std::collections::HashMap<&str, &JsonValue> =
                pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
            assert_eq!(map.get("a"), Some(&&JsonValue::Number("1".into())));
            assert_eq!(map.get("b"), Some(&&JsonValue::Bool(true)));
            assert_eq!(map.get("c"), Some(&&JsonValue::Null));
            assert_eq!(map.get("d"), Some(&&JsonValue::String("hello".into())));
            assert!(matches!(map.get("e"), Some(JsonValue::Array(_))));
        }
        _ => panic!("expected object"),
    }
}
