<?php

return [

    // The SDK key of one environment. Without it, nothing is sent.
    'api_key' => env('SUZZAI_API_KEY'),

    // The address of your suzzai server.
    'endpoint' => env('SUZZAI_ENDPOINT'),

    'enabled' => env('SUZZAI_ENABLED', true),

    // What to call this application in events. Defaults to the app's name.
    'service' => env('SUZZAI_SERVICE'),

    // The version of your application.
    'release' => env('SUZZAI_RELEASE'),

    // The share of events to send, from 0 to 1.
    'sample_rate' => env('SUZZAI_SAMPLE_RATE', 1),

    // Exception classes to skip, in addition to those Laravel doesn't report.
    'ignore' => [],

    // Regular expressions for more text to remove, such as '/customer-\d+/'.
    'redact' => [],

    // How many seconds sending may take. It happens after the response.
    'timeout' => env('SUZZAI_TIMEOUT', 3),

];
