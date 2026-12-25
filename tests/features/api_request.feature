Feature: Requests to an API
  The fixture server answers with what it was sent.

  Scenario: Ask for something
    When I send a GET request to "/_api/get"
    Then the response status should be 200
    And the response should contain "_api/get"
    And the response header "content-type" should contain "json"

  Scenario: Send JSON
    When I send a POST request to "/_api/post" with:
      """json
      {"name": "Alice", "role": {"name": "admin", "level": 3}}
      """
    Then the response status should be 200
    And the response should have:
      """json
      {"json": {"name": "Alice", "role": {"level": 3}}}
      """
    And the response field "json.role.name" should be "admin"

  Scenario: Delete something
    When I send a DELETE request to "/_api/delete"
    Then the response status should be 200

  Scenario: Use what was answered in a later step
    Given I remember "Alice" as "name"
    When I send a POST request to "/_api/post" with:
      """json
      {"name": "$name"}
      """
    Then the response field "json.name" should be "$name"
