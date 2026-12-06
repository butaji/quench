//! Case tables for the constructor and aggregate root regressions.

use super::super::super::promise::AggregateMode;

/// Spread and aggregate sources whose guest code fails after a collection, as
/// `(setup, spread_fails, aggregate_fails)`.
pub(super) const SPREAD_AGGREGATE_FAILURE_CASES: [(&str, bool, bool); 8] = [
    (
        "var source = [{rank: 1}]; var message; var options;",
        false,
        false,
    ),
    (
        "var source = {[Symbol.iterator]() {return {get next() {$262.gc(); throw new Error('next')}}}}; var message; var options;",
        true,
        true,
    ),
    (
        "var source = {[Symbol.iterator]() {return {next() {$262.gc(); throw new Error('next')}}}}; var message; var options;",
        true,
        true,
    ),
    (
        "var source = {[Symbol.iterator]() {return {next() {return {get done() {$262.gc(); throw new Error('done')}}}}}}; var message; var options;",
        true,
        true,
    ),
    (
        "var source = {[Symbol.iterator]() {return {next() {return {done: false, get value() {$262.gc(); throw new Error('value')}}}}}}; var message; var options;",
        true,
        true,
    ),
    (
        "var source = [{rank: 1}]; var message = {toString() {$262.gc(); throw new Error('message')}}; var options;",
        false,
        true,
    ),
    (
        "var source = [{rank: 1}]; var message; var options = new Proxy({}, {has() {$262.gc(); throw new Error('has')}});",
        false,
        true,
    ),
    (
        "var source = [{rank: 1}]; var message; var options = {get cause() {$262.gc(); throw new Error('cause')}};",
        false,
        true,
    ),
];

/// Rejecting aggregate inputs whose callbacks throw, as `(mode, resolve, input)`.
pub(super) const AGGREGATE_REJECT_CALLBACK_CASES: [(AggregateMode, &str, &str); 10] = [
    (
        AggregateMode::All,
        "get resolve() {$262.gc(); throw 'resolve';}",
        "[]",
    ),
    (
        AggregateMode::All,
        "get resolve() {return value => value;}",
        "({get [Symbol.iterator]() {$262.gc(); throw 'iterator';}})",
    ),
    (
        AggregateMode::All,
        "get resolve() {return value => value;}",
        "({[Symbol.iterator]() {return {next() {$262.gc(); throw 'next';}};}})",
    ),
    (
        AggregateMode::All,
        "get resolve() {return value => value;}",
        "({[Symbol.iterator]() {return {next() {return {get done() {$262.gc(); throw 'done';}};}};}})",
    ),
    (
        AggregateMode::All,
        "get resolve() {return value => value;}",
        "({[Symbol.iterator]() {return {next() {return {done:false, get value() {$262.gc(); throw 'value';}};}};}})",
    ),
    (
        AggregateMode::All,
        "get resolve() {return function() {$262.gc(); throw {rank:42};};}",
        "({[Symbol.iterator]() {return {next() {return {done:false,value:1};}, return() {$262.gc(); throw 'close';}};}})",
    ),
    (
        AggregateMode::AllSettled,
        "get resolve() {return function() {return {get then() {$262.gc(); throw {rank:42};}};};}",
        "[1]",
    ),
    (
        AggregateMode::Any,
        "get resolve() {return function() {return {then() {$262.gc(); throw {rank:42};}};};}",
        "[1]",
    ),
    (
        AggregateMode::AllKeyed,
        "get resolve() {return value => value;}",
        "new Proxy({}, {ownKeys() {return ['entry'];}, getOwnPropertyDescriptor() {$262.gc(); throw 'descriptor';}})",
    ),
    (
        AggregateMode::AllSettledKeyed,
        "get resolve() {return value => value;}",
        "({get first() {return {rank:42};}, get last() {$262.gc(); throw 'read';}})",
    ),
];
