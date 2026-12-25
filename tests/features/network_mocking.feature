Feature: Answers for the page
  Requests of the page are answered by the scenario.

  Scenario: Answer with JSON
    Given requests to "/api/data" are answered with:
      """json
      {"items": [1, 2, 3]}
      """
    And I am on "/network.html"
    When I click the "Fetch JSON" button
    Then I should see "[1, 2, 3]"
    And a GET request to "/api/data" should have been sent
    But no POST request to "/api/data" should have been sent

  Scenario: Answer with a status
    Given requests to "**/api/submit" are answered with status 201 and:
      """json
      {"id": 42}
      """
    And I am on "/network.html"
    When I click the "POST" button
    Then I should see "42"
    And a POST request to "/api/submit" should have been sent with:
      """json
      {"name": "test"}
      """

  Scenario: Answer with a file
    Given requests to "/api/data" are answered with the file "mocks/users.json"
    And I am on "/network.html"
    When I click the "Fetch JSON" button
    Then I should see "Alice"
    And I should see "Bob"

  Scenario: A page of its own
    Given requests to "http://mock.test/page" are answered with the file "mocks/page.html"
    When I go to "http://mock.test/page"
    Then the page title should be "Mocked Page"

  Scenario: A request that fails
    Given requests to "/api/data" fail
    And I am on "/network.html"
    When I click the "Fetch JSON" button
    Then a GET request to "/api/data" should have been sent
    And the element "#result" should be empty
