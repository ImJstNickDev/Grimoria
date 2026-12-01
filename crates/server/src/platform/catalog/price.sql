    LEFT JOIN LATERAL (
        WITH rates(symbol, copper_rate) AS (
            VALUES ('cp',1), ('sp',10), ('ep',50), ('gp',100), ('pp',1000)
        )
        SELECT CASE WHEN rate.symbol IS NOT NULL AND meaning.canonical
                      AND lot.step <= 1000 AND copper.value * lot.step <= 9007199254740991
                    THEN jsonb_strip_nulls(jsonb_build_object(
                        'amount', amount.value, 'originalAmount', trim_scale(amount.value)::text,
                        'currency', rate.symbol, 'quantityStep', nullif(lot.step,1),
                        'lotCopper', trunc(copper.value * lot.step)::bigint
                    )) END AS value,
               CASE WHEN rate.symbol IS NULL AND meaning.authorized THEN trim_scale(amount.value)::text END AS custom_amount,
               c.entry#>>'{data,symbol}' AS custom_symbol,
               c.release_id AS currency_release, c.entry_id AS currency_entry
        FROM grimoria.catalog_relations r
        JOIN price_currencies c ON (c.release_id,c.entry_id)=(r.target_release_id,r.target_entry_id)
        LEFT JOIN rates rate ON rate.symbol=lower(c.entry#>>'{data,symbol}')
        LEFT JOIN grimoria.catalog_relations exchange ON (exchange.release_id,exchange.entry_id)=(c.release_id,c.entry_id)
            AND exchange.kind='/exchange/currency/target'
        LEFT JOIN price_currencies target ON (target.release_id,target.entry_id)=(exchange.target_release_id,exchange.target_entry_id)
        LEFT JOIN rates target_rate ON target_rate.symbol=lower(target.entry#>>'{data,symbol}')
        CROSS JOIN LATERAL (VALUES (CASE WHEN jsonb_typeof(v.entry#>'{data,cost,amount}')='number'
            THEN (v.entry#>>'{data,cost,amount}')::numeric END)) amount(value)
        CROSS JOIN LATERAL (VALUES (amount.value * rate.copper_rate)) copper(value)
        CROSS JOIN LATERAL (VALUES (power(10::numeric, min_scale(copper.value)))) scale(value)
        CROSS JOIN LATERAL (VALUES (div(scale.value,gcd(scale.value,trunc(copper.value*scale.value))))) lot(step)
        CROSS JOIN LATERAL (VALUES (
            NOT (c.entry->'data' ? 'exchange') OR target.entry_id IS NOT NULL,
            NOT (c.entry->'data' ? 'exchange')
              OR CASE WHEN jsonb_typeof(c.entry#>'{data,exchange,amount}')='number'
                    THEN (c.entry#>>'{data,exchange,amount}')::numeric * target_rate.copper_rate = rate.copper_rate END
        )) meaning(authorized,canonical)
        WHERE (r.release_id,r.entry_id)=(v.release_id,v.entry_id)
          AND r.kind='/cost/currency/target'
          AND v.kind IN ('item','equipment','weapon','armor','shield','magic-item')
          AND amount.value >= 0
    ) price ON true
