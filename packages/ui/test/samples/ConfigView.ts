// Written by the tests of crates/core, see `sample` in its lib.rs.
import type { ConfigView } from '../../src/platform/backend';

export const samples = [
  {
    "config": {
      "version": 1,
      "settings": {
        "language": "system",
        "interval": 60,
        "failures": 2,
        "notifications": true,
        "rotate": 20,
        "hold": 60,
        "updateCheck": "ask",
        "kubectl": "",
        "kubeconfig": "",
        "nabuedit": "",
        "remote": false,
        "computer": ""
      },
      "grafana": [
        {
          "id": "g",
          "name": "a",
          "url": "https://g"
        }
      ],
      "entries": [
        {
          "id": "0",
          "name": "a",
          "group": "b",
          "system": "c",
          "symbol": "d",
          "paused": true,
          "interval": 60,
          "link": "e",
          "dashboard": "f",
          "log": {
            "type": "file",
            "path": "/a"
          },
          "check": {
            "type": "http",
            "url": "https://a",
            "head": false,
            "status": "",
            "contains": "",
            "jsonPath": "",
            "jsonValue": "",
            "slowMs": 0,
            "auth": "none",
            "user": "",
            "off": true
          }
        },
        {
          "id": "1",
          "name": "a",
          "group": "b",
          "system": "c",
          "symbol": "d",
          "paused": true,
          "interval": 60,
          "link": "e",
          "dashboard": "f",
          "log": {
            "type": "workload",
            "context": "a",
            "namespace": "b",
            "workload": "c"
          },
          "check": {
            "type": "tcp",
            "host": "a",
            "port": 1
          }
        },
        {
          "id": "2",
          "name": "a",
          "group": "b",
          "system": "c",
          "symbol": "d",
          "paused": true,
          "interval": 60,
          "link": "e",
          "dashboard": "f",
          "log": {
            "type": "workload",
            "context": "a",
            "namespace": "b",
            "workload": "c"
          },
          "check": {
            "type": "tls",
            "host": "a",
            "port": 1,
            "warnDays": 21
          }
        },
        {
          "id": "3",
          "name": "a",
          "group": "b",
          "system": "c",
          "symbol": "d",
          "paused": true,
          "interval": 60,
          "link": "e",
          "dashboard": "f",
          "log": {
            "type": "workload",
            "context": "a",
            "namespace": "b",
            "workload": "c"
          },
          "check": {
            "type": "ping",
            "host": "a"
          }
        },
        {
          "id": "4",
          "name": "a",
          "group": "b",
          "system": "c",
          "symbol": "d",
          "paused": true,
          "interval": 60,
          "link": "e",
          "dashboard": "f",
          "log": {
            "type": "workload",
            "context": "a",
            "namespace": "b",
            "workload": "c"
          },
          "check": {
            "type": "workloads",
            "context": "a",
            "namespace": "b",
            "names": [
              "c"
            ]
          }
        },
        {
          "id": "5",
          "name": "a",
          "group": "b",
          "system": "c",
          "symbol": "d",
          "paused": true,
          "interval": 60,
          "link": "e",
          "dashboard": "f",
          "log": {
            "type": "workload",
            "context": "a",
            "namespace": "b",
            "workload": "c"
          },
          "check": {
            "type": "grafana",
            "instance": "g",
            "folders": [
              "a"
            ],
            "groups": [
              "b"
            ],
            "without": [
              "c"
            ],
            "labels": {
              "d": "e"
            },
            "firing": "down"
          }
        },
        {
          "id": "6",
          "name": "a",
          "group": "b",
          "system": "c",
          "symbol": "d",
          "paused": true,
          "interval": 60,
          "link": "e",
          "dashboard": "f",
          "log": {
            "type": "workload",
            "context": "a",
            "namespace": "b",
            "workload": "c"
          },
          "check": {
            "type": "loki",
            "instance": "g",
            "source": "",
            "query": "{}",
            "minutes": 5,
            "warning": 1,
            "down": 2,
            "format": "f",
            "fields": [
              "a"
            ]
          }
        },
        {
          "id": "x",
          "name": "a",
          "group": "",
          "paused": false,
          "link": "",
          "check": {
            "type": "tcp",
            "host": "a",
            "port": 1
          }
        }
      ]
    },
    "path": "a",
    "problem": "b",
    "secrets": [
      "c"
    ],
    "version": "d",
    "log": "e",
    "adopted": 1
  },
  {
    "config": {
      "version": 1,
      "settings": {
        "language": "system",
        "interval": 60,
        "failures": 2,
        "notifications": true,
        "rotate": 20,
        "hold": 60,
        "updateCheck": "ask",
        "kubectl": "",
        "kubeconfig": "",
        "nabuedit": "",
        "remote": false,
        "computer": ""
      },
      "grafana": [
        {
          "id": "g",
          "name": "a",
          "url": "https://g"
        }
      ],
      "entries": [
        {
          "id": "0",
          "name": "a",
          "group": "b",
          "system": "c",
          "symbol": "d",
          "paused": true,
          "interval": 60,
          "link": "e",
          "dashboard": "f",
          "log": {
            "type": "file",
            "path": "/a"
          },
          "check": {
            "type": "http",
            "url": "https://a",
            "head": false,
            "status": "",
            "contains": "",
            "jsonPath": "",
            "jsonValue": "",
            "slowMs": 0,
            "auth": "none",
            "user": "",
            "off": true
          }
        },
        {
          "id": "1",
          "name": "a",
          "group": "b",
          "system": "c",
          "symbol": "d",
          "paused": true,
          "interval": 60,
          "link": "e",
          "dashboard": "f",
          "log": {
            "type": "workload",
            "context": "a",
            "namespace": "b",
            "workload": "c"
          },
          "check": {
            "type": "tcp",
            "host": "a",
            "port": 1
          }
        },
        {
          "id": "2",
          "name": "a",
          "group": "b",
          "system": "c",
          "symbol": "d",
          "paused": true,
          "interval": 60,
          "link": "e",
          "dashboard": "f",
          "log": {
            "type": "workload",
            "context": "a",
            "namespace": "b",
            "workload": "c"
          },
          "check": {
            "type": "tls",
            "host": "a",
            "port": 1,
            "warnDays": 21
          }
        },
        {
          "id": "3",
          "name": "a",
          "group": "b",
          "system": "c",
          "symbol": "d",
          "paused": true,
          "interval": 60,
          "link": "e",
          "dashboard": "f",
          "log": {
            "type": "workload",
            "context": "a",
            "namespace": "b",
            "workload": "c"
          },
          "check": {
            "type": "ping",
            "host": "a"
          }
        },
        {
          "id": "4",
          "name": "a",
          "group": "b",
          "system": "c",
          "symbol": "d",
          "paused": true,
          "interval": 60,
          "link": "e",
          "dashboard": "f",
          "log": {
            "type": "workload",
            "context": "a",
            "namespace": "b",
            "workload": "c"
          },
          "check": {
            "type": "workloads",
            "context": "a",
            "namespace": "b",
            "names": [
              "c"
            ]
          }
        },
        {
          "id": "5",
          "name": "a",
          "group": "b",
          "system": "c",
          "symbol": "d",
          "paused": true,
          "interval": 60,
          "link": "e",
          "dashboard": "f",
          "log": {
            "type": "workload",
            "context": "a",
            "namespace": "b",
            "workload": "c"
          },
          "check": {
            "type": "grafana",
            "instance": "g",
            "folders": [
              "a"
            ],
            "groups": [
              "b"
            ],
            "without": [
              "c"
            ],
            "labels": {
              "d": "e"
            },
            "firing": "down"
          }
        },
        {
          "id": "6",
          "name": "a",
          "group": "b",
          "system": "c",
          "symbol": "d",
          "paused": true,
          "interval": 60,
          "link": "e",
          "dashboard": "f",
          "log": {
            "type": "workload",
            "context": "a",
            "namespace": "b",
            "workload": "c"
          },
          "check": {
            "type": "loki",
            "instance": "g",
            "source": "",
            "query": "{}",
            "minutes": 5,
            "warning": 1,
            "down": 2,
            "format": "f",
            "fields": [
              "a"
            ]
          }
        },
        {
          "id": "x",
          "name": "a",
          "group": "",
          "paused": false,
          "link": "",
          "check": {
            "type": "tcp",
            "host": "a",
            "port": 1
          }
        }
      ]
    },
    "path": "a",
    "problem": null,
    "secrets": [
      "c"
    ],
    "version": "d",
    "log": "e",
    "adopted": null
  }
] satisfies ConfigView[];
