-- @name: search_persons
-- @description: Search persons by custodian_id with limit
-- @kind: query

SELECT 
    created_at,
    created_by,
    created_org_id,
    custodian_id,
    data_status
FROM bxd_core.dlc_ca_nhan
WHERE custodian_id = {{custodian_id}}
ORDER BY created_at DESC
LIMIT {{limit}};
