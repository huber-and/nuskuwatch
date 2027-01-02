// Written by the tests of crates/core, see `sample` in its lib.rs.
import type { Status } from '../../src/platform/backend';

export const samples = [
  {
    "overall": "ok",
    "entries": [
      {
        "id": "a",
        "name": "b",
        "group": "c",
        "system": "d",
        "symbol": "e",
        "kind": "http",
        "state": "ok",
        "since": 1,
        "checked": 2,
        "checking": false,
        "unconfirmed": true,
        "outcome": {
          "state": "ok",
          "message": "z",
          "latencyMs": 3,
          "details": [
            {
              "name": "a",
              "state": "down",
              "message": "b",
              "link": null,
              "workload": null
            },
            {
              "name": "a",
              "state": "down",
              "message": "b",
              "link": "x",
              "workload": "x"
            }
          ],
          "certain": false,
          "at": 4,
          "link": "y",
          "readTo": 5
        },
        "link": "f",
        "hasLog": false,
        "hasDashboard": true,
        "confirmable": false,
        "off": true
      },
      {
        "id": "a",
        "name": "b",
        "group": "c",
        "system": "d",
        "symbol": "e",
        "kind": "http",
        "state": "warning",
        "since": 1,
        "checked": 2,
        "checking": false,
        "unconfirmed": true,
        "outcome": {
          "state": "warning",
          "message": "z",
          "latencyMs": 3,
          "details": [
            {
              "name": "a",
              "state": "down",
              "message": "b",
              "link": null,
              "workload": null
            },
            {
              "name": "a",
              "state": "down",
              "message": "b",
              "link": "x",
              "workload": "x"
            }
          ],
          "certain": false,
          "at": 4,
          "link": "y",
          "readTo": 5
        },
        "link": "f",
        "hasLog": false,
        "hasDashboard": true,
        "confirmable": false,
        "off": true
      },
      {
        "id": "a",
        "name": "b",
        "group": "c",
        "system": "d",
        "symbol": "e",
        "kind": "http",
        "state": "down",
        "since": 1,
        "checked": 2,
        "checking": false,
        "unconfirmed": true,
        "outcome": {
          "state": "down",
          "message": "z",
          "latencyMs": 3,
          "details": [
            {
              "name": "a",
              "state": "down",
              "message": "b",
              "link": null,
              "workload": null
            },
            {
              "name": "a",
              "state": "down",
              "message": "b",
              "link": "x",
              "workload": "x"
            }
          ],
          "certain": false,
          "at": 4,
          "link": "y",
          "readTo": 5
        },
        "link": "f",
        "hasLog": false,
        "hasDashboard": true,
        "confirmable": false,
        "off": true
      },
      {
        "id": "a",
        "name": "b",
        "group": "c",
        "system": "d",
        "symbol": "e",
        "kind": "http",
        "state": "unknown",
        "since": 1,
        "checked": 2,
        "checking": false,
        "unconfirmed": true,
        "outcome": {
          "state": "unknown",
          "message": "z",
          "latencyMs": 3,
          "details": [
            {
              "name": "a",
              "state": "down",
              "message": "b",
              "link": null,
              "workload": null
            },
            {
              "name": "a",
              "state": "down",
              "message": "b",
              "link": "x",
              "workload": "x"
            }
          ],
          "certain": false,
          "at": 4,
          "link": "y",
          "readTo": 5
        },
        "link": "f",
        "hasLog": false,
        "hasDashboard": true,
        "confirmable": false,
        "off": true
      },
      {
        "id": "a",
        "name": "b",
        "group": "c",
        "system": "d",
        "symbol": "e",
        "kind": "http",
        "state": "paused",
        "since": 1,
        "checked": 2,
        "checking": false,
        "unconfirmed": true,
        "outcome": {
          "state": "paused",
          "message": "z",
          "latencyMs": 3,
          "details": [
            {
              "name": "a",
              "state": "down",
              "message": "b",
              "link": null,
              "workload": null
            },
            {
              "name": "a",
              "state": "down",
              "message": "b",
              "link": "x",
              "workload": "x"
            }
          ],
          "certain": false,
          "at": 4,
          "link": "y",
          "readTo": 5
        },
        "link": "f",
        "hasLog": false,
        "hasDashboard": true,
        "confirmable": false,
        "off": true
      }
    ],
    "mutedUntil": 6,
    "problem": "g",
    "board": true,
    "line": {
      "connected": false,
      "problem": "h"
    }
  },
  {
    "overall": "ok",
    "entries": [
      {
        "id": "a",
        "name": "b",
        "group": "c",
        "system": "d",
        "symbol": "e",
        "kind": "http",
        "state": "ok",
        "since": 1,
        "checked": null,
        "checking": false,
        "unconfirmed": true,
        "outcome": null,
        "link": null,
        "hasLog": false,
        "hasDashboard": true,
        "confirmable": false,
        "off": true
      },
      {
        "id": "a",
        "name": "b",
        "group": "c",
        "system": "d",
        "symbol": "e",
        "kind": "http",
        "state": "warning",
        "since": 1,
        "checked": null,
        "checking": false,
        "unconfirmed": true,
        "outcome": null,
        "link": null,
        "hasLog": false,
        "hasDashboard": true,
        "confirmable": false,
        "off": true
      },
      {
        "id": "a",
        "name": "b",
        "group": "c",
        "system": "d",
        "symbol": "e",
        "kind": "http",
        "state": "down",
        "since": 1,
        "checked": null,
        "checking": false,
        "unconfirmed": true,
        "outcome": null,
        "link": null,
        "hasLog": false,
        "hasDashboard": true,
        "confirmable": false,
        "off": true
      },
      {
        "id": "a",
        "name": "b",
        "group": "c",
        "system": "d",
        "symbol": "e",
        "kind": "http",
        "state": "unknown",
        "since": 1,
        "checked": null,
        "checking": false,
        "unconfirmed": true,
        "outcome": null,
        "link": null,
        "hasLog": false,
        "hasDashboard": true,
        "confirmable": false,
        "off": true
      },
      {
        "id": "a",
        "name": "b",
        "group": "c",
        "system": "d",
        "symbol": "e",
        "kind": "http",
        "state": "paused",
        "since": 1,
        "checked": null,
        "checking": false,
        "unconfirmed": true,
        "outcome": null,
        "link": null,
        "hasLog": false,
        "hasDashboard": true,
        "confirmable": false,
        "off": true
      }
    ],
    "mutedUntil": null,
    "problem": null,
    "board": null,
    "line": null
  }
] satisfies Status[];
