// Written by the tests of crates/core, see `sample` in its lib.rs.
import type { Charts } from '../../src/platform/backend';

export const samples = [
  {
    "title": "g",
    "from": 1,
    "to": 2,
    "refresh": 30,
    "panels": [
      {
        "title": "a",
        "kind": "lines",
        "width": 12,
        "unit": "bytes",
        "decimals": 1,
        "min": 0.5,
        "max": 1.5,
        "calc": "last",
        "steps": [
          {
            "value": 2.5,
            "color": "red"
          }
        ],
        "step": 30,
        "series": [
          {
            "name": "b",
            "points": [
              [
                1,
                2.5
              ]
            ]
          }
        ],
        "rows": [
          {
            "time": 1,
            "level": "WARN",
            "service": "c",
            "message": "d",
            "detail": "e"
          }
        ],
        "more": 3,
        "error": "f"
      },
      {
        "title": "a",
        "kind": "stat",
        "width": 12,
        "unit": "bytes",
        "decimals": null,
        "min": null,
        "max": null,
        "calc": "last",
        "steps": [
          {
            "value": null,
            "color": "red"
          }
        ],
        "step": 30,
        "series": [
          {
            "name": "b",
            "points": [
              [
                1,
                2.5
              ]
            ]
          }
        ],
        "rows": [
          {
            "time": 1,
            "level": "WARN",
            "service": "c",
            "message": "d",
            "detail": "e"
          }
        ],
        "more": 3,
        "error": null
      },
      {
        "title": "a",
        "kind": "log",
        "width": 12,
        "unit": "bytes",
        "decimals": null,
        "min": null,
        "max": null,
        "calc": "last",
        "steps": [
          {
            "value": null,
            "color": "red"
          }
        ],
        "step": 30,
        "series": [
          {
            "name": "b",
            "points": [
              [
                1,
                2.5
              ]
            ]
          }
        ],
        "rows": [
          {
            "time": 1,
            "level": "WARN",
            "service": "c",
            "message": "d",
            "detail": "e"
          }
        ],
        "more": 3,
        "error": null
      }
    ],
    "skipped": [
      "h"
    ]
  }
] satisfies Charts[];
